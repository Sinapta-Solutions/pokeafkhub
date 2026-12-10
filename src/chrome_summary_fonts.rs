use gtk::glib::translate::FromGlibPtrFull;
use gtk::prelude::*;
use gtk4 as gtk;
use std::{
    cell::OnceCell,
    ffi::{CString, c_void},
    os::unix::ffi::OsStrExt,
};

const APPROVED: &[&[u8]] = &[
    include_bytes!("../runtime/summary-fonts/tektur.ttf"),
    include_bytes!("../runtime/summary-fonts/barlow-semi-condensed.ttf"),
    include_bytes!("../runtime/summary-fonts/ibm-plex-sans.ttf"),
    include_bytes!("../runtime/summary-fonts/ibm-plex-mono.ttf"),
];

#[link(name = "pangocairo-1.0")]
unsafe extern "C" {
    fn pango_cairo_font_map_new() -> *mut gtk::pango::ffi::PangoFontMap;
}

#[link(name = "pangoft2-1.0")]
unsafe extern "C" {
    fn pango_fc_font_map_set_config(map: *mut gtk::pango::ffi::PangoFontMap, config: *mut c_void);
}

#[link(name = "fontconfig")]
unsafe extern "C" {
    fn FcInitLoadConfigAndFonts() -> *mut c_void;
    fn FcConfigAppFontAddFile(config: *mut c_void, file: *const u8) -> i32;
    fn FcConfigDestroy(config: *mut c_void);
}

struct FontFiles(Vec<gtk::gio::File>);

impl Drop for FontFiles {
    fn drop(&mut self) {
        for file in &self.0 {
            let _ = file.delete(gtk::gio::Cancellable::NONE);
        }
    }
}

thread_local! {
    static FONTS: OnceCell<Option<(gtk::pango::FontMap, FontFiles)>> = const { OnceCell::new() };
}

fn load() -> Option<(gtk::pango::FontMap, FontFiles)> {
    let mut files = FontFiles(Vec::new());
    let mut paths = Vec::new();

    for bytes in APPROVED {
        let (file, stream) = gtk::gio::File::new_tmp(Some("pokeafk-resumo-XXXXXX")).ok()?;
        let path = file.path();
        files.0.push(file);
        stream
            .output_stream()
            .write_all(bytes, gtk::gio::Cancellable::NONE)
            .ok()?;
        stream.close(gtk::gio::Cancellable::NONE).ok()?;
        paths.push(CString::new(path?.as_os_str().as_bytes()).ok()?);
    }

    // A private font map keeps the fonts of the other GTK surfaces intact.
    unsafe {
        let config = FcInitLoadConfigAndFonts();
        if config.is_null() {
            return None;
        }
        let loaded = paths
            .iter()
            .all(|path| FcConfigAppFontAddFile(config, path.as_ptr().cast()) != 0);
        let map = pango_cairo_font_map_new();
        if !map.is_null() && loaded {
            pango_fc_font_map_set_config(map, config);
        }
        FcConfigDestroy(config);
        if map.is_null() {
            return None;
        }
        let map = gtk::pango::FontMap::from_glib_full(map);
        loaded.then_some((map, files))
    }
}

pub(crate) fn install(root: &impl IsA<gtk::Widget>) {
    FONTS.with(|fonts| {
        if let Some((map, _)) = fonts.get_or_init(load) {
            root.set_font_map(Some(map));
        } else {
            eprintln!("Não foi possível carregar as fontes da página Resumo.");
        }
    });
}
