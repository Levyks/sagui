//! Fonts the application brought, in a DirectWrite collection of their own.
//! Nothing here but the look into it is linked unless [`register_font`] is
//! called.

use std::sync::{Mutex, PoisonError};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory5, IDWriteFontCollection,
    IDWriteInMemoryFontFileLoader,
};
use windows::core::Interface;

struct Bundled {
    loader: IDWriteInMemoryFontFileLoader,
    /// The files, renamed to the families the application gave them.
    files: Vec<(String, Vec<u8>)>,
    collection: IDWriteFontCollection,
}

// SAFETY: objects of the shared DirectWrite factory may be used from any thread.
unsafe impl Send for Bundled {}

static BUNDLED: Mutex<Option<Bundled>> = Mutex::new(None);

/// The collection which holds `family`, if the application brought it.
pub(super) fn collection_of(family: &str) -> Option<IDWriteFontCollection> {
    let bundled = BUNDLED.lock().unwrap_or_else(PoisonError::into_inner);
    let bundled = bundled.as_ref()?;
    bundled
        .files
        .iter()
        .any(|(name, _)| name == family)
        .then(|| bundled.collection.clone())
}

/// Makes the TTF or OTF file in `bytes` a face of the family `name`, for this
/// process. Any number of faces can share a name. `false` for a file
/// DirectWrite cannot use, and before Windows 10 1703.
pub fn register_font(name: &str, bytes: &[u8]) -> bool {
    let Some(file) = sagui_core::fonts::renamed(bytes, name) else {
        return false;
    };
    let mut bundled = BUNDLED.lock().unwrap_or_else(PoisonError::into_inner);
    let (loader, mut files) = match bundled.take() {
        Some(made) => (Some(made.loader), made.files),
        None => (None, Vec::new()),
    };
    files.push((name.to_owned(), file));
    match build(loader, &files) {
        Ok((loader, collection)) => {
            *bundled = Some(Bundled {
                loader,
                files,
                collection,
            });
            true
        }
        Err(_) => false,
    }
}

fn build(
    loader: Option<IDWriteInMemoryFontFileLoader>,
    files: &[(String, Vec<u8>)],
) -> windows::core::Result<(IDWriteInMemoryFontFileLoader, IDWriteFontCollection)> {
    unsafe {
        let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let loader = match loader {
            Some(loader) => loader,
            None => {
                let loader = factory.CreateInMemoryFontFileLoader()?;
                factory.RegisterFontFileLoader(&loader)?;
                loader
            }
        };
        let builder = factory.CreateFontSetBuilder()?;
        let builder: windows::Win32::Graphics::DirectWrite::IDWriteFontSetBuilder1 =
            builder.cast()?;
        for (_, data) in files {
            let Ok(length) = u32::try_from(data.len()) else {
                continue;
            };
            // With no owner the loader keeps a copy of its own.
            let file = loader.CreateInMemoryFontFileReference(
                &factory,
                data.as_ptr().cast(),
                length,
                None,
            )?;
            // Takes the named weights of a variable font too.
            builder.AddFontFile(&file)?;
        }
        let set = builder.CreateFontSet()?;
        let collection = factory.CreateFontCollectionFromFontSet(&set)?.cast()?;
        Ok((loader, collection))
    }
}
