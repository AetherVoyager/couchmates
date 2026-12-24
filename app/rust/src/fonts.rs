//! The Flutter app's type: Bricolage Grotesque for headings, and the system's
//! own face (Segoe UI on Windows) for everything else.
use eframe::egui::{Context, FontData, FontDefinitions, FontFamily, FontId};

/// Regular, semibold and bold files of the body face.
#[cfg(windows)]
const BODY: [&str; 3] = ["segoeui.ttf", "seguisb.ttf", "segoeuib.ttf"];
#[cfg(not(windows))]
const BODY: [&str; 3] = ["NotoSans-Regular.ttf", "NotoSans-SemiBold.ttf", "NotoSans-Bold.ttf"];

/// The system's colour emoji, used for what the body face doesn't have.
#[cfg(windows)]
const EMOJI: &str = "seguiemj.ttf";
#[cfg(not(windows))]
const EMOJI: &str = "NotoColorEmoji.ttf";

fn system_file(name: &str) -> Option<Vec<u8>> {
    #[cfg(windows)]
    let folder = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
    #[cfg(not(windows))]
    let folder = std::path::PathBuf::from("/usr/share/fonts/truetype/noto");
    std::fs::read(folder.join(name)).ok()
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        ("Bricolage Bold", include_bytes!("../../ui/assets/fonts/BricolageGrotesque-Bold.ttf").as_slice()),
        ("Bricolage ExtraBold", include_bytes!("../../ui/assets/fonts/BricolageGrotesque-ExtraBold.ttf").as_slice()),
        ("Material Icons", include_bytes!("../assets/MaterialIconsRound-Regular.otf").as_slice()),
    ] {
        fonts.font_data.insert(name.into(), FontData::from_static(bytes).into());
    }
    // egui's own emoji are one colour, and would be used before the system's.
    for list in fonts.families.values_mut() {
        list.retain(|name| name != "NotoEmoji-Regular" && name != "emoji-icon-font");
    }
    if let Some(bytes) = system_file(EMOJI) {
        fonts.font_data.insert(EMOJI.into(), FontData::from_owned(bytes).into());
        fonts.families.entry(FontFamily::Proportional).or_default().push(EMOJI.into());
    }
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut regular = fallback.clone();
    for (family, file) in [FontFamily::Proportional, named("Semibold"), named("Bold")].into_iter().zip(BODY) {
        let mut list = regular.clone();
        if let Some(bytes) = system_file(file) {
            fonts.font_data.insert(file.into(), FontData::from_owned(bytes).into());
            list.insert(0, file.into());
        }
        if family == FontFamily::Proportional {
            regular = list.clone();
        }
        fonts.families.insert(family, list);
    }
    for (family, face) in [("Heading", "Bricolage Bold"), ("Display", "Bricolage ExtraBold")] {
        let mut list = regular.clone();
        list.insert(0, face.into());
        fonts.families.insert(named(family), list);
    }
    fonts.families.insert(named("Icons"), vec!["Material Icons".into()]);
    ctx.set_fonts(fonts);
}

fn named(name: &'static str) -> FontFamily {
    FontFamily::Name(name.into())
}

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}
/// Material's space between the letters of running text at a size.
pub fn tracking(size: f32) -> f32 {
    match size {
        ..11.5 => 0.5,
        11.5..13. => 0.4,
        13.0..15.0 => 0.25,
        15.0..17.0 => 0.5,
        _ => 0.,
    }
}
/// Buttons, names and small titles.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, named("Semibold"))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, named("Bold"))
}
/// Page and section titles.
pub fn heading(size: f32) -> FontId {
    FontId::new(size, named("Heading"))
}
/// The name of a title over its artwork.
pub fn display(size: f32) -> FontId {
    FontId::new(size, named("Display"))
}
pub fn icon(size: f32) -> FontId {
    FontId::new(size, named("Icons"))
}
