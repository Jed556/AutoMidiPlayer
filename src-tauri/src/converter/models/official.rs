//! The two default add-ons have independent releases, caches and retry clocks.
//! Only the picker combines them. It keeps the existing short model IDs so
//! draft references, settings and managed filenames stay stable.
use super::{Check, Icons, Store};
use crate::converter::{network, read, regular_file, write, Result};
use amp_core::transcription::catalog::{Catalog, DETTATO_CATALOG_URL, MUSCRIPTOR_CATALOG_URL};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::converter) enum Official {
    MuScriptor,
    Dettato,
}

impl Official {
    pub fn url(self) -> &'static str {
        match self {
            Self::MuScriptor => MUSCRIPTOR_CATALOG_URL,
            Self::Dettato => DETTATO_CATALOG_URL,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::MuScriptor => "muscriptor",
            Self::Dettato => "dettato",
        }
    }

    pub fn seed(self) -> &'static [u8] {
        match self {
            Self::MuScriptor => include_bytes!("./muscriptor-manifest.json"),
            Self::Dettato => include_bytes!("./dettato-manifest.json"),
        }
    }

    fn default_model(self) -> &'static str {
        match self {
            Self::MuScriptor => "medium",
            Self::Dettato => "dettato",
        }
    }

    fn root(self, store: &Store) -> Result<PathBuf> {
        Ok(store.installations(self.default_model())?.root)
    }

    fn parse(self, bytes: &[u8]) -> Result<Catalog> {
        let mut catalog = Catalog::parse(bytes).map_err(|e| e.to_string())?;
        let (order, engine): (&[&str], _) = match self {
            Self::MuScriptor => (&["small", "medium", "large"], "muscriptor.cpp"),
            Self::Dettato => (&["dettato"], "dettato.cpp"),
        };
        if catalog.id != self.id()
            || catalog.default_model != self.default_model()
            || catalog.models.len() != order.len()
            || catalog.models.iter().any(|m| {
                !order.contains(&m.id.as_str())
                    || m.engine != engine
                    || m.packages
                        .values()
                        .any(|p| !network::allowed(&p.download_url, false))
                    || m.bytes > 16 * 1024 * 1024 * 1024
                    || !network::allowed(&m.download_url, false)
            })
        {
            return Err(format!("Incompatible {} model catalog.", self.id()));
        }
        catalog
            .models
            .sort_by_key(|m| order.iter().position(|id| *id == m.id));
        Ok(catalog)
    }

    // Development ZIPs use disposable keys. Keep their metadata out of the
    // release catalog cache and leave its refresh history untouched.
    #[cfg(debug_assertions)]
    fn staged(self, store: &Store) -> Option<PathBuf> {
        let path = store
            .local_catalogs
            .as_ref()?
            .join(format!("{}.json", self.id()));
        path.is_file().then_some(path)
    }

    pub fn catalog(self, store: &Store) -> Result<Catalog> {
        let cached = self.cached_catalog(store)?;
        #[cfg(debug_assertions)]
        if let Some(path) = self.staged(store) {
            return self.parse(&std::fs::read(path).map_err(|e| e.to_string())?);
        }
        Ok(cached)
    }

    fn cached_catalog(self, store: &Store) -> Result<Catalog> {
        let path = self.root(store)?.join("manifest.json");
        if regular_file(&path)?
            && path.metadata().map_err(|e| e.to_string())?.len()
                <= amp_core::transcription::catalog::MAX_BYTES
        {
            if let Ok(catalog) = self.parse(&std::fs::read(&path).map_err(|e| e.to_string())?) {
                return Ok(catalog);
            }
        }
        let catalog = self.parse(self.seed())?;
        write(&path, &catalog)?;
        Ok(catalog)
    }

    fn check_path(self, store: &Store) -> Result<PathBuf> {
        Ok(self.root(store)?.join("last-check.json"))
    }

    pub(super) fn check(self, store: &Store) -> Result<Check> {
        #[cfg(debug_assertions)]
        if self.staged(store).is_some() {
            return Ok(Check::default());
        }
        Ok(read::<Check>(&self.check_path(store)?)?.unwrap_or_default())
    }

    pub fn begin_check(self, store: &Store, now: u64, manual: bool) -> Result<bool> {
        #[cfg(debug_assertions)]
        if self.staged(store).is_some() {
            return Ok(false);
        }
        let mut check = self.check(store)?;
        if !check.begin(now, store.refresh_interval(manual)) {
            return Ok(false);
        }
        write(&self.check_path(store)?, &check)?;
        Ok(true)
    }

    pub fn finish_check(self, store: &Store, data: Result<Vec<u8>>) -> Result<()> {
        let mut check = self.check(store)?;
        let refresh = data.and_then(|bytes| {
            let candidate = self.parse(&bytes)?;
            let current = self.cached_catalog(store)?;
            let version = |v: &str| semver::Version::parse(v).map_err(|e| e.to_string());
            if version(&candidate.version)? < version(&current.version)? {
                return Err("Ignored an older release of the model catalog.".into());
            }
            if current.models.iter().any(|m| !m.packages.is_empty())
                && candidate.models.iter().any(|m| m.packages.is_empty())
            {
                return Err("The new catalog is missing its engine packages.".into());
            }
            write(&self.root(store)?.join("manifest.json"), &candidate)
        });
        if refresh.is_ok() {
            check.last_success = check.last_attempt;
        }
        check.error = refresh.as_ref().err().cloned();
        write(&self.check_path(store)?, &check)?;
        refresh
    }
}

impl Store {
    pub fn catalog(&self) -> Result<Catalog> {
        self.combined_catalog(None)
    }

    pub(super) fn combined_catalog(&self, icons: Option<&mut Icons>) -> Result<Catalog> {
        let mut list = Official::MuScriptor.catalog(self)?;
        let other = Official::Dettato.catalog(self)?;
        if let Some(icons) = icons {
            for (source, catalog) in [(Official::MuScriptor, &list), (Official::Dettato, &other)] {
                // The saved manifest may predate artwork. Keep its worker and
                // weights metadata intact while displaying the bundled icon.
                if let Some(icon) = catalog.icon.as_deref() {
                    icons.add(source.url(), Some(icon));
                } else if let Ok(seed) = Catalog::parse(source.seed()) {
                    icons.add(source.url(), seed.icon.as_deref());
                }
            }
        }
        if list.version != other.version {
            list.version = format!("{} · dettato {}", list.version, other.version);
        }
        // The combined picker starts with dettato. Each repository retains
        // its own default for links that omit the model ID.
        list.default_model = other.default_model;
        list.models.extend(other.models);
        Ok(list)
    }
}
