// Modified by Longbridge for gpui-fast.
// Modified by Longbridge for gpui-fast.
//! Fonts whose traits CoreText can't read.
//!
//! font-kit reads a font's weight, width, slant and symbolic traits as
//! numbers and panics when one isn't. Upstream skips such a font when it
//! loads a family. On some Macs that is every font of the families on disk
//! (Menlo, Helvetica, Arial, each face of each) while the system UI font
//! reads fine, so a family of them loaded as no fonts, and text asking for
//! one had nothing to draw with.
//!
//! Such a font is now kept (upstream still logs it), its traits taken as
//! regular wherever they're read: it draws as itself, and the family's faces
//! can't be told apart by weight or style.

use core_foundation::{number::CFNumber, string::CFStringRef};
use core_text::font_descriptor::{
    kCTFontSlantTrait, kCTFontSymbolicTrait, kCTFontWeightTrait, kCTFontWidthTrait,
};
use font_kit::{font::Font, properties::Properties};

/// Whether CoreText gives each of `font`'s traits as a number.
pub(crate) fn readable(font: &Font) -> bool {
    let traits = font.native_font().all_traits();
    let keys: [CFStringRef; 4] = unsafe {
        [
            kCTFontSymbolicTrait,
            kCTFontWidthTrait,
            kCTFontWeightTrait,
            kCTFontSlantTrait,
        ]
    };
    keys.into_iter().all(|key| {
        traits
            .find(key)
            .is_some_and(|value| value.downcast::<CFNumber>().is_some())
    })
}

/// `font`'s properties, or regular ones when its traits can't be read.
pub(crate) fn properties(font: &Font) -> Properties {
    if readable(font) {
        let mut properties = font.properties();
        // Agent's change: font-kit reads Core Text's medium, 0.23, as 530 instead of 500, and CSS matching then gives
        // text of weight 500 the regular face.
        for weight in [500., 600.] {
            if (properties.weight.0 - weight).abs() < 35. {
                properties.weight = font_kit::properties::Weight(weight);
            }
        }
        properties
    } else {
        Properties::default()
    }
}

/// Agent's change: the system font's medium and semibold faces weigh 510 and 590 on its axis. A browser asks the axis
/// for the 500 and 600 the text names, whose glyphs are a little narrower and wider.
pub(crate) fn exact_weight(font: &mut Font) {
    use core_foundation::{base::TCFType, number::CFNumber, number::CFNumberRef};
    use core_text::{
        font::{CTFont, CTFontNameSpecifier, new_from_descriptor},
        font_descriptor::{CTFontDescriptor, CTFontDescriptorRef},
    };
    unsafe extern "C" {
        fn CTFontDescriptorCreateCopyWithVariation(
            original: CTFontDescriptorRef,
            axis: CFNumberRef,
            value: f64,
        ) -> CTFontDescriptorRef;
    }
    let native: CTFont = font.native_font();
    let weight = match native
        .get_string_by_name_key(CTFontNameSpecifier::PostScript)
        .as_deref()
    {
        Some(".SFNS-Medium" | ".SFNS-MediumItalic") => 500.,
        Some(".SFNS-Semibold" | ".SFNS-SemiboldItalic") => 600.,
        _ => return,
    };
    let axis = CFNumber::from(i32::from_be_bytes(*b"wght"));
    // SAFETY: the descriptor and the number live through the call, whose result is ours to release.
    let varied = unsafe {
        CTFontDescriptor::wrap_under_create_rule(CTFontDescriptorCreateCopyWithVariation(
            native.copy_descriptor().as_concrete_TypeRef(),
            axis.as_concrete_TypeRef(),
            weight,
        ))
    };
    *font = unsafe { Font::from_native_font(&new_from_descriptor(&varied, native.pt_size())) };
}
