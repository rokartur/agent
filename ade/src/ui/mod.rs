//! The interface. Each area of it is a module that ports the web interface's modules of the same area, view by view and
//! pixel by pixel: colors come from `look`, icons from `icons`, texts from `i18n`, data from `query` and `live`.

pub mod icons;
pub mod nav;
pub mod quit;
pub mod tabs;
pub mod workspace;

use gpui_kit::actions;

actions!(ade, [OpenApplicationMenu]);
