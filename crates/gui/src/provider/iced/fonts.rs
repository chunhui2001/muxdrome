//! Static instances of the macOS system font for iced.
//!
//! cosmic-text shapes a variable font at its default axes (SF `opsz` 28, the
//! tight Display cut) and only varies `wght` while rasterizing. WebKit and
//! gpui use the optical size that matches the font size, so iced gets its own
//! static instances built from `SFNS.ttf` at startup.

use std::borrow::Cow;
use std::path::PathBuf;

use allsorts::binary::read::ReadScope;
use allsorts::binary::write::{WriteBinary, WriteBuffer};
use allsorts::error::ParseError;
use allsorts::font_data::FontData;
use allsorts::tables::{owned, FontTableProvider, NameTable};
use allsorts::tag;
use allsorts::variations;
use iced::font::{Family, Weight};
use iced::Font;

const SOURCE: &str = "/System/Library/Fonts/SFNS.ttf";

/// Body text: SF at the 11-17px optical size, regular / semibold / bold.
pub const TEXT_FAMILY: &str = "Muxdrome SF Text";
/// Buttons: the mockups use weight 650, which has no `Weight` variant.
pub const BUTTON_FAMILY: &str = "Muxdrome SF Button";
/// Toggle label: 22px bold, optical size 22.
pub const TOGGLE_FAMILY: &str = "Muxdrome SF Toggle";

struct Instance {
    family: &'static str,
    opsz: f32,
    wght: f32,
}

const INSTANCES: [Instance; 5] = [
    Instance {
        family: TEXT_FAMILY,
        opsz: 17.0,
        wght: 400.0,
    },
    Instance {
        family: TEXT_FAMILY,
        opsz: 17.0,
        wght: 600.0,
    },
    Instance {
        family: TEXT_FAMILY,
        opsz: 17.0,
        wght: 700.0,
    },
    Instance {
        family: BUTTON_FAMILY,
        opsz: 17.0,
        wght: 650.0,
    },
    Instance {
        family: TOGGLE_FAMILY,
        opsz: 22.0,
        wght: 700.0,
    },
];

pub struct Fonts {
    pub data: Vec<Cow<'static, [u8]>>,
    pub text: Font,
    pub button: Font,
    pub toggle: Font,
    pub log: Font,
}

impl Fonts {
    pub fn load() -> Self {
        let log = named(crate::common::log_font::FAMILY, Weight::Normal);
        let noto = Cow::Borrowed(crate::common::log_font::BYTES);
        match build() {
            Ok(mut data) => {
                data.push(noto);
                Self {
                    data,
                    text: named(TEXT_FAMILY, Weight::Normal),
                    button: named(BUTTON_FAMILY, Weight::Bold),
                    toggle: named(TOGGLE_FAMILY, Weight::Bold),
                    log,
                }
            }
            Err(err) => {
                log::warn!("system font instances unavailable, using default: {err}");
                let system = named("System Font", Weight::Normal);
                Self {
                    data: vec![noto],
                    text: system,
                    button: Font {
                        weight: Weight::Semibold,
                        ..system
                    },
                    toggle: Font {
                        weight: Weight::Bold,
                        ..system
                    },
                    log,
                }
            }
        }
    }
}

fn named(family: &'static str, weight: Weight) -> Font {
    Font {
        family: Family::Name(family),
        weight,
        ..Font::DEFAULT
    }
}

fn build() -> anyhow::Result<Vec<Cow<'static, [u8]>>> {
    let meta = std::fs::metadata(SOURCE)?;
    let stamp = meta
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let cache = cache_dir();
    let paths: Vec<PathBuf> = INSTANCES
        .iter()
        .map(|i| {
            cache.join(format!(
                "{}-{}-{}-{}-{stamp}.ttf",
                i.family.replace(' ', ""),
                i.opsz,
                i.wght,
                meta.len()
            ))
        })
        .collect();
    if let Ok(cached) = paths
        .iter()
        .map(|path| std::fs::read(path).map(Cow::Owned))
        .collect::<std::io::Result<Vec<_>>>()
    {
        return Ok(cached);
    }
    let data = instantiate()?;
    if std::fs::create_dir_all(&cache).is_ok() {
        for (path, bytes) in paths.iter().zip(&data) {
            if let Err(err) = std::fs::write(path, bytes) {
                log::warn!("could not cache font instance {}: {err}", path.display());
            }
        }
    }
    Ok(data)
}

fn cache_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Library/Caches/muxdrome/fonts")
}

fn instantiate() -> anyhow::Result<Vec<Cow<'static, [u8]>>> {
    let bytes = std::fs::read(SOURCE)?;
    let scope = ReadScope::new(&bytes);
    let font = scope.read::<FontData<'_>>().map_err(debug)?;
    let provider = font.table_provider(0).map_err(debug)?;
    let mut out = Vec::with_capacity(INSTANCES.len());
    for instance in &INSTANCES {
        let renamed = Renamed::new(&provider, instance.family)?;
        let axes = [100.0, instance.opsz, 400.0, instance.wght].map(Into::into);
        let (data, _) = variations::instance(&renamed, &axes).map_err(debug)?;
        out.push(Cow::Owned(data));
    }
    Ok(out)
}

fn debug(err: impl std::fmt::Debug) -> anyhow::Error {
    anyhow::anyhow!("{err:?}")
}

/// Serves the source font with its family names replaced, so instances do
/// not collide with the installed "System Font" in fontdb.
struct Renamed<'a, P> {
    inner: &'a P,
    name: Vec<u8>,
}

impl<'a, P: FontTableProvider> Renamed<'a, P> {
    fn new(inner: &'a P, family: &str) -> anyhow::Result<Self> {
        let data = inner.read_table_data(tag::NAME).map_err(debug)?;
        let table = ReadScope::new(&data)
            .read::<NameTable<'_>>()
            .map_err(debug)?;
        let mut table = owned::NameTable::try_from(&table).map_err(debug)?;
        table.replace_entries(NameTable::FONT_FAMILY_NAME, family);
        table.replace_entries(NameTable::TYPOGRAPHIC_FAMILY_NAME, family);
        let mut buffer = WriteBuffer::new();
        owned::NameTable::write(&mut buffer, &table).map_err(debug)?;
        Ok(Self {
            inner,
            name: buffer.into_inner(),
        })
    }
}

impl<P: FontTableProvider> FontTableProvider for Renamed<'_, P> {
    fn table_data(&self, tag: u32) -> Result<Option<Cow<'_, [u8]>>, ParseError> {
        if tag == tag::NAME {
            Ok(Some(Cow::Borrowed(&self.name)))
        } else {
            self.inner.table_data(tag)
        }
    }

    fn has_table(&self, tag: u32) -> bool {
        self.inner.has_table(tag)
    }

    fn table_tags(&self) -> Option<Vec<u32>> {
        self.inner.table_tags()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_named_static_instances() {
        if !std::path::Path::new(SOURCE).exists() {
            return;
        }
        let data = instantiate().expect("instances");
        assert_eq!(data.len(), INSTANCES.len());
        for (bytes, instance) in data.iter().zip(&INSTANCES) {
            let scope = ReadScope::new(bytes);
            let font = scope.read::<FontData<'_>>().expect("font");
            let provider = font.table_provider(0).expect("provider");
            assert!(!provider.has_table(tag::FVAR));
            let name = provider.read_table_data(tag::NAME).expect("name");
            let name = ReadScope::new(&name).read::<NameTable<'_>>().expect("name");
            assert_eq!(
                name.string_for_id(NameTable::TYPOGRAPHIC_FAMILY_NAME)
                    .as_deref(),
                Some(instance.family)
            );
        }
    }
}
