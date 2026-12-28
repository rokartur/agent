//! Agent's addition: blurs what lies under an element, see `gpui-fast/src/fast/backdrop.rs`.
//!
//! A backdrop reads what the frame has drawn so far, which no pass may do with its own target. So the pass ends, the
//! element's part of the target is made smaller and blurred in two passes, and a new pass goes on over the old
//! pixels. A frame with a backdrop draws every quad in order, without the depth buffer: see `fast_frame`.
//!
//! An element that fades as one picture is drawn as it is, over a copy of what was under it, which then comes back over
//! it by as much as it is let through. For its blur, the difference between the two is blurred.

use std::ptr::NonNull;

use anyhow::{Context as _, Result};
use gpui::{DevicePixels, PolychromeSprite, PrimitiveBatch, Scene, Size, Undertone, undertone_of};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBlitCommandEncoder, MTLOrigin, MTLSize, MTLBlendOperation, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder,
    MTLDevice, MTLLibrary, MTLLoadAction, MTLPixelFormat, MTLPrimitiveType,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureDescriptor,
    MTLTextureUsage, MTLViewport,
};

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
type Encoder = Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>;

/// The blur keeps more than eight bits a color, or a dark one shows its steps.
const FORMAT: MTLPixelFormat = MTLPixelFormat::RGBA16Float;
/// Sizes whose textures are kept for the next frame.
const KEPT: usize = 8;

/// The pass a scene is drawn in, which a backdrop ends and begins again.
pub(crate) struct Pass<'a> {
    pub(crate) encoder: Encoder,
    pub(crate) command_buffer: &'a ProtocolObject<dyn MTLCommandBuffer>,
    pub(crate) texture: &'a ProtocolObject<dyn MTLTexture>,
    pub(crate) depth: Texture,
    /// Whether everything under an element is in `texture`. A tile holds only its own layer.
    pub(crate) whole: bool,
}

struct Pipelines {
    shrink: Pipeline,
    blur: Pipeline,
    draw: Pipeline,
    difference: Pipeline,
    fade: Pipeline,
    soft: Pipeline,
}

/// What was under an element that fades, and where.
struct Kept {
    of: i32,
    texture: Texture,
    region: [f32; 4],
}

#[derive(Default)]
pub(crate) struct Backdrops {
    /// Of the elements that are drawn now.
    kept: Vec<Kept>,
    /// Textures for them that no element needs any more.
    free: Vec<((usize, usize), Texture)>,
    pipelines: Option<Pipelines>,
    /// Two textures of each size, the one used last at the end.
    textures: Vec<((usize, usize), [Texture; 2])>,
}

/// Whether `scene` has a backdrop, in its rounded clips too.
pub(crate) fn has_backdrop(scene: &Scene) -> bool {
    scene
        .polychrome_sprites
        .iter()
        .any(|sprite| undertone_of(sprite).is_some())
        || scene
            .layers
            .frames
            .iter()
            .filter(|frame| frame.tile_size == 0)
            .filter_map(|frame| frame.content.scene())
            .any(has_backdrop)
}

impl Backdrops {
    /// Before a scene of its own.
    pub(crate) fn begin(&mut self) {
        self.kept.clear();
        if self.free.len() > KEPT {
            self.free.drain(..self.free.len() - KEPT);
        }
    }

    fn pipelines(&mut self, device: &ProtocolObject<dyn MTLDevice>, library: impl FnOnce() -> Result<Retained<ProtocolObject<dyn MTLLibrary>>>) -> Result<()> {
        if self.pipelines.is_none() {
            let library = library()?;
            self.pipelines = Some(Pipelines {
                shrink: pipeline(device, &library, "backdrop_pass_vertex", "backdrop_shrink_fragment", None)?,
                blur: pipeline(device, &library, "backdrop_pass_vertex", "backdrop_blur_fragment", None)?,
                draw: pipeline(device, &library, "backdrop_vertex", "backdrop_fragment", Some(Blend::Over))?,
                difference: pipeline(device, &library, "backdrop_pass_vertex", "fade_difference_fragment", None)?,
                fade: pipeline(device, &library, "backdrop_vertex", "fade_fragment", Some(Blend::Share))?,
                soft: pipeline(device, &library, "backdrop_vertex", "fade_soft_fragment", Some(Blend::Instead))?,
            });
        }
        Ok(())
    }

    /// Draws one backdrop, or the beginning or the end of an element that fades. The encoder of `pass` may be another
    /// one afterwards, with nothing bound.
    pub(crate) fn draw(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        library: impl FnOnce() -> Result<Retained<ProtocolObject<dyn MTLLibrary>>>,
        sprite: &PolychromeSprite,
        viewport: Size<DevicePixels>,
        pass: &mut Pass,
        bind: impl FnOnce(&ProtocolObject<dyn MTLRenderCommandEncoder>) -> Result<()>,
    ) -> Result<()> {
        match undertone_of(sprite) {
            Some(Undertone::Backdrop { blur }) if pass.whole => self.draw_backdrop(device, library, sprite, blur, viewport, pass, bind),
            Some(Undertone::Keep { of }) => self.keep(device, sprite, of, viewport, pass, bind),
            Some(Undertone::Fade { blur, of }) => self.fade(device, library, sprite, (of, blur), viewport, pass, bind),
            _ => Ok(()),
        }
    }

    fn keep(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        sprite: &PolychromeSprite,
        of: i32,
        viewport: Size<DevicePixels>,
        pass: &mut Pass,
        bind: impl FnOnce(&ProtocolObject<dyn MTLRenderCommandEncoder>) -> Result<()>,
    ) -> Result<()> {
        let shown = sprite.bounds.intersect(&sprite.content_mask.bounds);
        let (left, top) = (shown.left().0.max(0.).floor(), shown.top().0.max(0.).floor());
        let width = shown.right().0.min(viewport.width.0 as f32).ceil() - left;
        let height = shown.bottom().0.min(viewport.height.0 as f32).ceil() - top;
        if width < 1. || height < 1. || pass.texture.isFramebufferOnly() {
            return Ok(());
        }
        let size = (width as usize, height as usize);
        let texture = match self.free.iter().position(|(free, _)| *free == size) {
            Some(index) => self.free.remove(index).1,
            None => texture(device, size, pass.texture.pixelFormat())?,
        };
        pass.encoder.endEncoding();
        let copy = pass.command_buffer.blitCommandEncoder().context("creating the encoder that keeps what is under an element");
        if let Ok(copy) = &copy {
            // SAFETY: The part lies within the frame's texture and fills the other one, which has the same format.
            unsafe {
                copy.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    pass.texture,
                    0,
                    0,
                    MTLOrigin { x: left as usize, y: top as usize, z: 0 },
                    MTLSize { width: size.0, height: size.1, depth: 1 },
                    &texture,
                    0,
                    0,
                    MTLOrigin { x: 0, y: 0, z: 0 },
                );
            }
            copy.endEncoding();
        }
        pass.encoder = resume(pass)?;
        copy?;
        self.kept.push(Kept { of, texture, region: [left, top, width, height] });
        bind(&pass.encoder)
    }

    #[allow(clippy::too_many_arguments)]
    fn fade(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        library: impl FnOnce() -> Result<Retained<ProtocolObject<dyn MTLLibrary>>>,
        sprite: &PolychromeSprite,
        (of, blur): (i32, f32),
        viewport: Size<DevicePixels>,
        pass: &mut Pass,
        bind: impl FnOnce(&ProtocolObject<dyn MTLRenderCommandEncoder>) -> Result<()>,
    ) -> Result<()> {
        let Some(index) = self.kept.iter().position(|kept| kept.of == of) else {
            return Ok(());
        };
        let Kept { texture: kept, region, .. } = self.kept.swap_remove(index);
        self.pipelines(device, library)?;
        let size = (region[2] as usize, region[3] as usize);
        let mut difference = None;
        if blur > 0. {
            let [first, second] = self.textures(device, size)?;
            let pipelines = self.pipelines.as_ref().context("backdrop pipelines")?;
            pass.encoder.endEncoding();
            let step = [1. / size.0 as f32, 1. / size.1 as f32];
            let drawn = draw_whole(pass.command_buffer, &pipelines.difference, &[pass.texture, &*kept], &first, region, [0.; 4])
                .and_then(|()| draw_whole(pass.command_buffer, &pipelines.blur, &[&*first], &second, region, [step[0], 0., blur, 0.]))
                .and_then(|()| draw_whole(pass.command_buffer, &pipelines.blur, &[&*second], &first, region, [0., step[1], blur, 0.]));
            pass.encoder = resume(pass)?;
            drawn?;
            difference = Some(first);
        }
        let pipelines = self.pipelines.as_ref().context("backdrop pipelines")?;
        let encoder = &pass.encoder;
        encoder.setViewport(whole(viewport.width.0 as f64, viewport.height.0 as f64));
        bind(encoder)?;
        encoder.setRenderPipelineState(if difference.is_some() { &pipelines.soft } else { &pipelines.fade });
        encoder.setBlendColorRed_green_blue_alpha(0., 0., 0., 1. - sprite.opacity);
        // SAFETY: Metal copies the live values, whose layouts are the shader's, and retains the textures.
        unsafe {
            let bytes = NonNull::from(sprite).cast();
            let length = size_of::<PolychromeSprite>();
            encoder.setVertexBytes_length_atIndex(bytes, length, 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&viewport).cast(), size_of_val(&viewport), 1);
            encoder.setFragmentBytes_length_atIndex(bytes, length, 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&region).cast(), size_of_val(&region), 1);
            encoder.setFragmentTexture_atIndex(Some(&kept), 0);
            encoder.setFragmentTexture_atIndex(difference.as_deref(), 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
        }
        self.free.push((size, kept));
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_backdrop(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        library: impl FnOnce() -> Result<Retained<ProtocolObject<dyn MTLLibrary>>>,
        sprite: &PolychromeSprite,
        blur: f32,
        viewport: Size<DevicePixels>,
        pass: &mut Pass,
        bind: impl FnOnce(&ProtocolObject<dyn MTLRenderCommandEncoder>) -> Result<()>,
    ) -> Result<()> {
        let bounds = sprite.bounds;
        let left = bounds.left().0.max(0.);
        let top = bounds.top().0.max(0.);
        let width = bounds.right().0.min(viewport.width.0 as f32) - left;
        let height = bounds.bottom().0.min(viewport.height.0 as f32) - top;
        if width < 1. || height < 1. || pass.texture.isFramebufferOnly() {
            return Ok(());
        }
        self.pipelines(device, library)?;
        // A wide blur needs no more pixels than this.
        let factor = match blur {
            blur if blur >= 8. => 4.,
            blur if blur >= 4. => 2.,
            _ => 1.,
        };
        let size = (
            (width / factor).ceil() as usize,
            (height / factor).ceil() as usize,
        );
        let [first, second] = self.textures(device, size)?;
        let pipelines = self.pipelines.as_ref().context("backdrop pipelines")?;
        let region = [left, top, width, height];

        pass.encoder.endEncoding();
        let drawn = (|| {
            let spread = if factor > 1. { factor / 4. } else { 0. };
            draw_whole(pass.command_buffer, &pipelines.shrink, &[pass.texture], &first, region, [spread, 0., 0., 0.])?;
            let sigma = (blur / factor).max(0.001);
            let step = [1. / size.0 as f32, 1. / size.1 as f32];
            draw_whole(pass.command_buffer, &pipelines.blur, &[&*first], &second, region, [step[0], 0., sigma, 0.])?;
            draw_whole(pass.command_buffer, &pipelines.blur, &[&*second], &first, region, [0., step[1], sigma, 0.])
        })();
        // The old pass has ended, so a new one begins whatever happened between them.
        pass.encoder = resume(pass)?;
        drawn?;

        let encoder = &pass.encoder;
        encoder.setViewport(whole(viewport.width.0 as f64, viewport.height.0 as f64));
        bind(encoder)?;
        encoder.setRenderPipelineState(&pipelines.draw);
        // SAFETY: Metal copies the live values, whose layouts are the shader's, and retains the texture.
        unsafe {
            let bytes = NonNull::from(sprite).cast();
            let length = size_of::<PolychromeSprite>();
            encoder.setVertexBytes_length_atIndex(bytes, length, 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&viewport).cast(), size_of_val(&viewport), 1);
            encoder.setFragmentBytes_length_atIndex(bytes, length, 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&region).cast(), size_of_val(&region), 1);
            encoder.setFragmentTexture_atIndex(Some(&first), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
        }
        Ok(())
    }

    fn textures(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        size: (usize, usize),
    ) -> Result<[Texture; 2]> {
        let kept = self.textures.iter().position(|(kept, _)| *kept == size);
        let entry = match kept {
            Some(index) => self.textures.remove(index),
            None => (size, [texture(device, size, FORMAT)?, texture(device, size, FORMAT)?]),
        };
        let textures = entry.1.clone();
        self.textures.push(entry);
        if self.textures.len() > KEPT {
            self.textures.remove(0);
        }
        Ok(textures)
    }
}

fn texture(device: &ProtocolObject<dyn MTLDevice>, (width, height): (usize, usize), format: MTLPixelFormat) -> Result<Texture> {
    let descriptor = MTLTextureDescriptor::new();
    // SAFETY: Both sizes are positive and no bigger than the frame's.
    unsafe {
        descriptor.setWidth(width);
        descriptor.setHeight(height);
    }
    descriptor.setPixelFormat(format);
    descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
    descriptor.setStorageMode(MTLStorageMode::Private);
    device
        .newTextureWithDescriptor(&descriptor)
        .context("allocating a backdrop texture")
}

/// How what is drawn in the frame meets what is there.
#[derive(Clone, Copy)]
enum Blend {
    Over,
    /// As much of it as the blend color's alpha says, and the rest of the other.
    Share,
    Instead,
}

fn pipeline(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    vertex: &str,
    fragment: &str,
    in_frame: Option<Blend>,
) -> Result<Pipeline> {
    let function = |name: &str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .with_context(|| format!("locating the function {name}"))
    };
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setLabel(Some(&NSString::from_str(fragment)));
    descriptor.setVertexFunction(Some(function(vertex)?.as_ref()));
    descriptor.setFragmentFunction(Some(function(fragment)?.as_ref()));
    // SAFETY: Index zero is within the pipeline's color attachment array.
    let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    if let Some(blend) = in_frame {
        let [source, source_alpha, rest] = match blend {
            Blend::Share => [MTLBlendFactor::BlendAlpha, MTLBlendFactor::BlendAlpha, MTLBlendFactor::OneMinusBlendAlpha],
            _ => [MTLBlendFactor::SourceAlpha, MTLBlendFactor::One, MTLBlendFactor::OneMinusSourceAlpha],
        };
        color.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        color.setBlendingEnabled(!matches!(blend, Blend::Instead));
        color.setRgbBlendOperation(MTLBlendOperation::Add);
        color.setAlphaBlendOperation(MTLBlendOperation::Add);
        color.setSourceRGBBlendFactor(source);
        color.setSourceAlphaBlendFactor(source_alpha);
        color.setDestinationRGBBlendFactor(rest);
        color.setDestinationAlphaBlendFactor(rest);
        descriptor.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
    } else {
        color.setPixelFormat(FORMAT);
    }
    device
        .newRenderPipelineStateWithDescriptor_error(&descriptor)
        .with_context(|| format!("creating the pipeline of {fragment}"))
}

fn whole(width: f64, height: f64) -> MTLViewport {
    MTLViewport {
        originX: 0.,
        originY: 0.,
        width,
        height,
        znear: 1.,
        zfar: 1.,
    }
}

/// Fills `target` from `sources`.
fn draw_whole(
    command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
    pipeline: &ProtocolObject<dyn MTLRenderPipelineState>,
    sources: &[&ProtocolObject<dyn MTLTexture>],
    target: &ProtocolObject<dyn MTLTexture>,
    region: [f32; 4],
    values: [f32; 4],
) -> Result<()> {
    let descriptor = MTLRenderPassDescriptor::new();
    // SAFETY: Index zero is within the render pass's color attachment array.
    let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    color.setTexture(Some(target));
    color.setLoadAction(MTLLoadAction::DontCare);
    color.setStoreAction(MTLStoreAction::Store);
    let encoder = command_buffer
        .renderCommandEncoderWithDescriptor(&descriptor)
        .context("creating a backdrop encoder")?;
    encoder.setRenderPipelineState(pipeline);
    // SAFETY: Metal copies both live values, whose layouts are the shader's, and retains the texture.
    unsafe {
        encoder.setFragmentBytes_length_atIndex(NonNull::from(&region).cast(), size_of_val(&region), 0);
        encoder.setFragmentBytes_length_atIndex(NonNull::from(&values).cast(), size_of_val(&values), 1);
        for (index, source) in sources.iter().enumerate() {
            encoder.setFragmentTexture_atIndex(Some(source), index);
        }
        encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
    }
    encoder.endEncoding();
    Ok(())
}

/// The frame's pass once more, over what it has drawn.
fn resume(pass: &Pass) -> Result<Encoder> {
    let descriptor = MTLRenderPassDescriptor::new();
    // SAFETY: Index zero is within the render pass's color attachment array.
    let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    color.setTexture(Some(pass.texture));
    color.setLoadAction(MTLLoadAction::Load);
    color.setStoreAction(MTLStoreAction::Store);
    color.setClearColor(MTLClearColor { red: 0., green: 0., blue: 0., alpha: 0. });
    let depth = descriptor.depthAttachment();
    depth.setTexture(Some(&pass.depth));
    depth.setLoadAction(MTLLoadAction::Clear);
    depth.setClearDepth(0.);
    depth.setStoreAction(MTLStoreAction::DontCare);
    pass.command_buffer
        .renderCommandEncoderWithDescriptor(&descriptor)
        .context("creating the encoder after a backdrop")
}

/// The backdrops of a batch of sprites, none when it is a batch of pictures.
pub(crate) fn in_batch<'a>(scene: &'a Scene, batch: &PrimitiveBatch) -> &'a [PolychromeSprite] {
    match batch {
        PrimitiveBatch::PolychromeSprites { range, .. }
            if scene.polychrome_sprites.get(range.start).is_some_and(|first| undertone_of(first).is_some()) =>
        {
            &scene.polychrome_sprites[range.clone()]
        }
        _ => &[],
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::metal_renderer::MetalRenderer;
    use gpui::{Bounds, ContentMask, Hsla, Pixels, ScaledPixels, point, size};

    fn quad(scene: &mut Scene, left: f32, width: f32, color: Hsla) {
        let bounds = Bounds {
            origin: point(ScaledPixels(left), ScaledPixels(0.)),
            size: size(ScaledPixels(width), ScaledPixels(64.)),
        };
        scene.insert_primitive(gpui::Quad {
            bounds,
            content_mask: ContentMask { bounds },
            background: color.into(),
            ..Default::default()
        });
    }

    fn drawn(saturate: f32) -> image::RgbaImage {
        let mut scene = Scene::default();
        quad(&mut scene, 0., 64., gpui::red());
        quad(&mut scene, 64., 64., gpui::blue());
        // The middle half of the picture.
        let bounds = Bounds {
            origin: point(ScaledPixels(32.), ScaledPixels(16.)),
            size: size(ScaledPixels(64.), ScaledPixels(32.)),
        };
        scene.insert_primitive(gpui::backdrop_sprite(
            gpui::Backdrop { blur: Pixels::from(8.), saturate },
            1.,
            1.,
            bounds,
            ContentMask { bounds },
            Default::default(),
        ));
        // What comes after a backdrop is not in it.
        quad(&mut scene, 60., 1., gpui::green());
        scene.finish();
        let mut renderer = MetalRenderer::new_headless(Default::default()).expect("a renderer");
        renderer
            .render_scene_to_image(&scene, size(DevicePixels(128), DevicePixels(64)))
            .expect("a picture")
    }

    #[test]
    fn a_backdrop_blurs_what_is_under_it_and_only_there() {
        let picture = drawn(1.);
        let at = |x, y| picture.get_pixel(x, y).0;
        // Outside of it the edge stays sharp.
        assert_eq!((at(63, 4), at(64, 4)), ([255, 0, 0, 255], [0, 0, 255, 255]));
        // Inside, the two colors have run into each other, the same way on both sides.
        let (left, right) = (at(62, 32), at(65, 32));
        assert!(left[0] > 100 && left[2] > 80, "{left:?}");
        assert!((left[0] as i32 - right[2] as i32).abs() < 6, "{left:?} {right:?}");
        assert!(at(40, 32)[0] > 200, "{:?}", at(40, 32));
        // The quad over it is as it was: gpui's green is CSS's, half as bright as the channel goes.
        assert_eq!(at(60, 32), [0, 128, 0, 255]);
        assert!(at(59, 32)[1] < 4, "{:?}", at(59, 32));
    }

    #[test]
    fn elements_that_fade_beside_each_other_keep_their_own_ground() {
        let mut scene = Scene::default();
        quad(&mut scene, 0., 64., gpui::red());
        quad(&mut scene, 64., 64., gpui::blue());
        // Beside each other they are drawn together: both begin before either ends.
        for (of, left, width) in [(1, 0., 40.), (2, 70., 50.)] {
            let bounds = Bounds { origin: point(ScaledPixels(left), ScaledPixels(0.)), size: size(ScaledPixels(width), ScaledPixels(64.)) };
            let part = |kind: u32| {
                let mut sprite = gpui::backdrop_sprite(gpui::Backdrop { blur: Pixels::from(0.), saturate: 1. }, 1., 0.5, bounds, ContentMask { bounds }, Default::default());
                (sprite.tile.tile_id, sprite.tile.bounds.size.width) = (gpui::TileId(kind), DevicePixels(of));
                sprite
            };
            scene.insert_primitive(part(1));
            quad(&mut scene, left, width, gpui::white());
            scene.insert_primitive(part(2));
        }
        scene.finish();
        let mut renderer = MetalRenderer::new_headless(Default::default()).expect("a renderer");
        let picture = renderer.render_scene_to_image(&scene, size(DevicePixels(128), DevicePixels(64))).expect("a picture");
        let near = |x: u32, color: [u8; 3]| {
            let at = picture.get_pixel(x, 32).0;
            assert!(color.iter().zip(at).all(|(color, at)| color.abs_diff(at) < 3), "{x}: {at:?} for {color:?}");
        };
        near(20, [255, 128, 128]);
        near(50, [255, 0, 0]);
        near(90, [128, 128, 255]);
        near(125, [0, 0, 255]);
    }

    #[test]
    fn an_edge_within_a_pixel_covers_a_part_of_it() {
        let mut scene = Scene::default();
        quad(&mut scene, 0., 128., gpui::white());
        quad(&mut scene, 10.25, 20.5, gpui::black());
        scene.finish();
        let mut renderer = MetalRenderer::new_headless(Default::default()).expect("a renderer");
        let picture = renderer.render_scene_to_image(&scene, size(DevicePixels(128), DevicePixels(64))).expect("a picture");
        let at = |x| picture.get_pixel(x, 32).0[0];
        assert_eq!((at(9), at(11), at(29), at(31)), (255, 0, 0, 255));
        assert!(at(10).abs_diff(64) < 4 && at(30).abs_diff(64) < 4, "{} {}", at(10), at(30));
    }

    #[test]
    fn a_backdrop_without_saturation_is_gray() {
        let [red, green, blue, _] = drawn(0.).get_pixel(40, 32).0;
        assert!(red.abs_diff(green) < 3 && green.abs_diff(blue) < 3, "{red} {green} {blue}");
    }
}
