//! PDFKit, through the few messages the preview needs.

use std::ffi::c_void;

use objc2::encode::{Encoding, RefEncode};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::CGAffineTransform;
use objc2_foundation::{NSArray, NSData, NSPoint, NSRange, NSRect, NSString, NSURL};

use super::Refused;
use super::{Area, Selection, Target, UNREADABLE, web_link};

#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {}

/// Opaque, for the type a message expects.
#[repr(C)]
struct CGContext([u8; 0]);

// SAFETY: this is how Objective-C writes the type behind a CGContextRef.
unsafe impl RefEncode for CGContext {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGContext", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGBitmapContextCreate(data: *mut c_void, width: usize, height: usize, bits: usize, row: usize, space: *mut c_void, info: u32) -> *mut CGContext;
    fn CGContextScaleCTM(context: *mut CGContext, x: f64, y: f64);
    fn CGContextRelease(context: *mut CGContext);
}

/// The part of a page that is shown, `kPDFDisplayBoxCropBox`.
const CROP: isize = 1;

/// A PDFDocument, or a page of it.
type Object = Retained<AnyObject>;

pub struct Document(Object);

// SAFETY: PDFKit's documents are no part of the interface and have no thread of their own; `Pdf` lets one caller at a
// time in.
unsafe impl Send for Document {}

/// From a page's own space, which starts at the bottom, to the shown page.
struct Space {
    turn: CGAffineTransform,
    width: f64,
    height: f64,
}

impl Space {
    fn area(&self, rect: NSRect) -> Area {
        let corner = |x: f64, y: f64| (self.turn.a * x + self.turn.c * y + self.turn.tx, self.turn.b * x + self.turn.d * y + self.turn.ty);
        let (x, y) = corner(rect.origin.x, rect.origin.y);
        let (x2, y2) = corner(rect.origin.x + rect.size.width, rect.origin.y + rect.size.height);
        let part = |value: f64| (value / self.width) as f32;
        Area { x: part(x.min(x2)), y: part(self.height - y.max(y2)), width: part((x2 - x).abs()), height: part((y2 - y).abs()) }
    }

    fn point(&self, x: f32, y: f32) -> NSPoint {
        let CGAffineTransform { a, b, c, d, tx, ty } = self.turn;
        let (x, y) = (f64::from(x) * self.width - tx, self.height - f64::from(y) * self.width - ty);
        let area = a * d - b * c;
        NSPoint::new((d * x - c * y) / area, (a * y - b * x) / area)
    }
}

impl Document {
    pub fn open(bytes: &[u8], password: Option<&str>) -> Result<Document, Refused> {
        autoreleasepool(|_| {
            let data = NSData::with_bytes(bytes);
            // SAFETY: the messages and their types are those of PDFDocument.
            unsafe {
                let document: Option<Object> = msg_send![msg_send![class!(PDFDocument), alloc], initWithData: &*data];
                let document = document.ok_or(UNREADABLE)?;
                let locked: bool = msg_send![&*document, isLocked];
                if locked {
                    let password = password.ok_or(Refused::Locked { incorrect: false })?;
                    let open: bool = msg_send![&*document, unlockWithPassword: &*NSString::from_str(password)];
                    if !open {
                        return Err(Refused::Locked { incorrect: true });
                    }
                }
                Ok(Document(document))
            }
        })
    }

    pub fn pages(&self) -> usize {
        // SAFETY: as above.
        unsafe { msg_send![&*self.0, pageCount] }
    }

    fn page(&self, index: usize) -> Option<(Object, Space)> {
        if index >= self.pages() {
            return None;
        }
        // SAFETY: the page exists; the messages and their types are those of PDFPage.
        unsafe {
            let page: Option<Object> = msg_send![&*self.0, pageAtIndex: index];
            let page = page?;
            let bounds: NSRect = msg_send![&*page, boundsForBox: CROP];
            let rotation: isize = msg_send![&*page, rotation];
            let turn: CGAffineTransform = msg_send![&*page, transformForBox: CROP];
            let (width, height) = if rotation % 180 == 0 { (bounds.size.width, bounds.size.height) } else { (bounds.size.height, bounds.size.width) };
            Some((page, Space { turn, width, height }))
        }
    }

    pub fn size(&self, page: usize) -> Option<(f32, f32)> {
        autoreleasepool(|_| self.page(page).map(|(_, space)| (space.width as f32, space.height as f32)))
    }

    /// The page on white, four bytes to a pixel: blue, green, red and one that is always full.
    pub fn draw(&self, page: usize, (width, height): (u32, u32)) -> Option<Vec<u8>> {
        let (columns, rows) = (width as usize, height as usize);
        let mut pixels = vec![255; columns * rows * 4];
        autoreleasepool(|_| {
            let (page, space) = self.page(page)?;
            // SAFETY: the context draws into `pixels`, which outlives it, with the row and size it is told.
            unsafe {
                let colors = CGColorSpaceCreateDeviceRGB();
                // Little-endian words with the unused byte first, so blue comes first in memory.
                let context = CGBitmapContextCreate(pixels.as_mut_ptr().cast(), columns, rows, 8, columns * 4, colors, 2 << 12 | 6);
                CGColorSpaceRelease(colors);
                if context.is_null() {
                    return None;
                }
                CGContextScaleCTM(context, f64::from(width) / space.width, f64::from(height) / space.height);
                let _: () = msg_send![&*page, setDisplaysAnnotations: false];
                let _: () = msg_send![&*page, drawWithBox: CROP, toContext: context];
                CGContextRelease(context);
            }
            Some(())
        })?;
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Some(pixels)
    }

    pub fn links(&self, page: usize, most: usize) -> Vec<(Area, Target)> {
        autoreleasepool(|_| {
            let Some((page, space)) = self.page(page) else { return Vec::new() };
            // SAFETY: the messages and their types are those of PDFPage, PDFAnnotation and PDFDestination.
            unsafe {
                let annotations: Retained<NSArray<AnyObject>> = msg_send![&*page, annotations];
                let target = |annotation: &AnyObject| {
                    let url: Option<Retained<NSURL>> = msg_send![annotation, URL];
                    if let Some(link) = url.and_then(|url| url.absoluteString()).and_then(|url| web_link(&url.to_string())) {
                        return Some(Target::Web(link));
                    }
                    let destination: Option<Object> = msg_send![annotation, destination];
                    let page: Option<Object> = msg_send![&*destination?, page];
                    let index: usize = msg_send![&*self.0, indexForPage: &*page?];
                    (index < self.pages()).then_some(Target::Page(index))
                };
                let links = annotations.iter().take(most).filter_map(|annotation| {
                    let kind: Option<Retained<NSString>> = msg_send![&*annotation, type];
                    let bounds: NSRect = msg_send![&*annotation, bounds];
                    kind.filter(|kind| kind.to_string() == "Link")?;
                    Some((space.area(bounds), target(&annotation)?))
                });
                links.collect()
            }
        })
    }

    pub fn text(&self, page: usize) -> String {
        autoreleasepool(|_| {
            let Some((page, _)) = self.page(page) else { return String::new() };
            // SAFETY: as above.
            let text: Option<Retained<NSString>> = unsafe { msg_send![&*page, string] };
            text.map(|text| text.to_string()).unwrap_or_default()
        })
    }

    /// The lines of a PDFSelection and where they are.
    fn lines(&self, selection: &AnyObject) -> Vec<(usize, Area)> {
        // SAFETY: the messages and their types are those of PDFSelection.
        unsafe {
            let lines: Retained<NSArray<AnyObject>> = msg_send![selection, selectionsByLine];
            let place = |line: Object| {
                let pages: Retained<NSArray<AnyObject>> = msg_send![&*line, pages];
                let page = pages.firstObject()?;
                let index: usize = msg_send![&*self.0, indexForPage: &*page];
                let bounds: NSRect = msg_send![&*line, boundsForPage: &*page];
                Some((index, self.page(index)?.1.area(bounds)))
            };
            lines.iter().take(10_000).filter_map(place).collect()
        }
    }

    /// Where `length` UTF-16 units of the page's text from `start` are.
    pub fn areas(&self, page: usize, start: usize, length: usize) -> Vec<Area> {
        autoreleasepool(|_| {
            let Some((page, _)) = self.page(page) else { return Vec::new() };
            // SAFETY: as above; a range out of the text gives no selection.
            let selection: Option<Object> = unsafe { msg_send![&*page, selectionForRange: NSRange::new(start, length)] };
            selection.map(|selection| self.lines(&selection).into_iter().map(|(_, area)| area).collect()).unwrap_or_default()
        })
    }

    pub fn select(&self, from: (usize, f32, f32), to: (usize, f32, f32)) -> Selection {
        autoreleasepool(|_| {
            let (Some((first, start)), Some((last, end))) = (self.page(from.0), self.page(to.0)) else { return Selection::default() };
            // SAFETY: the messages and their types are those of PDFDocument and PDFSelection.
            unsafe {
                let selection: Option<Object> =
                    msg_send![&*self.0, selectionFromPage: &*first, atPoint: start.point(from.1, from.2), toPage: &*last, atPoint: end.point(to.1, to.2)];
                let Some(selection) = selection else { return Selection::default() };
                let text: Option<Retained<NSString>> = msg_send![&*selection, string];
                Selection { text: text.map(|text| text.to_string()).unwrap_or_default(), lines: self.lines(&selection) }
            }
        })
    }
}
