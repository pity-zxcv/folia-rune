//! The core's shader-primitive contract — vendored `iced_wgpu::primitive`
//! semantics without the iced dependency.
//!
//! A [`CorePrimitive`] is produced by a style's `view()` (the `Shader` layer) and
//! driven by `VisualizerCore::render`: `prepare` (with device+queue) runs on the
//! host's prepare step, `render` receives an encoder + target view. This mirrors
//! `iced::widget::shader::Primitive`/`Pipeline` so style pipelines port
//! mechanically.

use crate::core::{Rectangle, Size, Transformation};

use std::any::{Any, TypeId};
use std::collections::HashMap;

/// The dimensions of the viewport — vendored `iced::widget::shader::Viewport`.
#[derive(Debug, Clone, Copy)]
pub struct Viewport {
    /// The physical size of the viewport.
    physical_size: Size<u32>,

    /// The scale factor of the viewport.
    scale_factor: f32,
}

impl Viewport {
    /// Returns the physical size of the viewport.
    pub fn physical_size(&self) -> Size<u32> {
        self.physical_size
    }

    /// Returns the physical width of the viewport.
    pub fn physical_width(&self) -> u32 {
        self.physical_size.width
    }

    /// Returns the physical height of the viewport.
    pub fn physical_height(&self) -> u32 {
        self.physical_size.height
    }

    /// Returns the scale factor of the viewport.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// Returns the projection matrix of the viewport — the same orthographic
    /// transform iced passes to shader primitives.
    pub fn projection(&self) -> Transformation {
        Transformation::orthographic(self.physical_width(), self.physical_height())
    }
}

impl Viewport {
    /// Creates a new [`Viewport`] with the given physical size and scale factor.
    pub fn with_physical_size(physical_size: Size<u32>, scale_factor: f32) -> Self {
        Self {
            physical_size,
            scale_factor,
        }
    }
}

/// A pipeline used by a [`CorePrimitive`] — vendored `iced_wgpu::primitive::Pipeline`.
pub trait CorePipeline {
    /// Creates the [`CorePipeline`] with the given device, queue, and target
    /// surface format.
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self;

    /// Trims unused cached resources — called once per frame.
    fn trim(&mut self) {}
}

/// A renderable primitive produced by a `Shader` layer — vendored
/// `iced_wgpu::primitive::Primitive` verbatim in shape.
pub trait CorePrimitive: Send + Sync {
    /// The [`CorePipeline`] this primitive renders with.
    type Pipeline: CorePipeline + 'static;

    /// Prepares any internal state and uploads GPU data needed to render the
    /// primitive.
    ///
    /// `bounds` are the logical bounds of the primitive's slot; `viewport`
    /// describes the current render target.
    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    );

    /// Draws the primitive inside an existing [`wgpu::RenderPass`].
    ///
    /// Returns `true` if anything was drawn — used by hosts that batch
    /// primitives into a shared pass. The default renders nothing.
    fn draw(&self, _pipeline: &Self::Pipeline, _render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        false
    }

    /// Renders the primitive into `target` through the given `encoder`.
    ///
    /// `clip_bounds` are physical pixels. The default renders nothing —
    /// primitives that only draw inside a shared pass don't need it.
    fn render(
        &self,
        _pipeline: &Self::Pipeline,
        _encoder: &mut wgpu::CommandEncoder,
        _target: &wgpu::TextureView,
        _clip_bounds: &Rectangle<u32>,
    ) {
    }
}

/// Type-erased pipeline storage — replaces iced_wgpu's `Storage`.
///
/// Keyed by `TypeId` of the pipeline type; `trim` is invoked on all live
/// pipelines each frame.
#[derive(Default)]
pub struct PipelineStore {
    map: HashMap<TypeId, Box<dyn AnyPipeline>>,
}

trait AnyPipeline: Send + Sync {
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn trim_pipeline(&mut self);
}

impl<T: CorePipeline + Send + Sync + 'static> AnyPipeline for T {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn trim_pipeline(&mut self) {
        self.trim();
    }
}

impl PipelineStore {
    /// Creates an empty [`PipelineStore`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the pipeline of type `P`, creating it if absent.
    pub fn get<P: CorePipeline + Send + Sync + 'static>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> &mut P {
        self.map
            .entry(TypeId::of::<P>())
            .or_insert_with(|| Box::new(P::new(device, queue, format)))
            .as_any_mut()
            .downcast_mut::<P>()
            .expect("pipeline type matches TypeId")
    }

    /// Trims all live pipelines — call once per frame after rendering.
    pub fn trim(&mut self) {
        for pipeline in self.map.values_mut() {
            pipeline.trim_pipeline();
        }
    }

    /// Returns the pipeline of type `P` if it exists (i.e. `prepare` already ran).
    pub fn get_existing<P: CorePipeline + Send + Sync + 'static>(&mut self) -> Option<&mut P> {
        self.map.get_mut(&TypeId::of::<P>())?.as_any_mut().downcast_mut::<P>()
    }
}

/// A type-erased [`CorePrimitive`] — lets the render driver hold primitives of
/// different concrete types in one z-ordered layer list.
///
/// Pipeline lookup is mediated through [`PipelineStore`]: `prepare` creates the
/// pipeline if absent, `draw`/`render` expect it to exist.
pub trait DynPrimitive: Send + Sync {
    /// Prepares GPU state via the primitive's typed pipeline in `store`.
    fn prepare(
        &self,
        store: &mut PipelineStore,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        bounds: &Rectangle,
        viewport: &Viewport,
    );

    /// Draws inside an existing pass — `true` if anything was drawn.
    fn draw(&self, store: &mut PipelineStore, render_pass: &mut wgpu::RenderPass<'_>) -> bool;

    /// Renders into `target` in its own pass.
    fn render(
        &self,
        store: &mut PipelineStore,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    );
}

impl<T: CorePrimitive + 'static> DynPrimitive for T
where
    T::Pipeline: Send + Sync,
{
    fn prepare(
        &self,
        store: &mut PipelineStore,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let pipeline = store.get::<T::Pipeline>(device, queue, format);
        CorePrimitive::prepare(self, pipeline, device, queue, bounds, viewport);
    }

    fn draw(&self, store: &mut PipelineStore, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        let Some(pipeline) = store.get_existing::<T::Pipeline>() else { return false };
        CorePrimitive::draw(self, pipeline, render_pass)
    }

    fn render(
        &self,
        store: &mut PipelineStore,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let Some(pipeline) = store.get_existing::<T::Pipeline>() else { return };
        CorePrimitive::render(self, pipeline, encoder, target, clip_bounds);
    }
}

/// Erases a [`CorePrimitive`] into a [`DynPrimitive`] box.
pub fn erase<T: CorePrimitive + 'static>(primitive: T) -> Box<dyn DynPrimitive>
where
    T::Pipeline: Send + Sync,
{
    Box::new(primitive)
}

/// The state and logic of a `Shader` layer — vendored
/// `iced::widget::shader::Program` semantics.
///
/// `Theme` is dropped (styles never read it); `Event` is the vendored
/// mouse/touch/window subset.
pub trait Program<Message> {
    /// The internal state of the program.
    type State: Default + 'static;

    /// The type of primitive this program can draw.
    type Primitive: CorePrimitive + 'static;

    /// Updates the internal [`State`] of the program. This can be used to
    /// reflect state changes based on events. You can return an [`Action`] to
    /// publish a message, request a redraw, or capture the event.
    ///
    /// [`State`]: Self::State
    fn update(
        &self,
        _state: &mut Self::State,
        _event: &crate::core::event::Event,
        _bounds: Rectangle,
        _cursor: crate::core::mouse::Cursor,
    ) -> Option<crate::Action<Message>> {
        None
    }

    /// Draws the [`Primitive`].
    ///
    /// [`Primitive`]: Self::Primitive
    fn draw(
        &self,
        state: &Self::State,
        cursor: crate::core::mouse::Cursor,
        bounds: Rectangle,
    ) -> Self::Primitive;

    /// Returns the current mouse interaction of the program.
    fn mouse_interaction(
        &self,
        _state: &Self::State,
        _bounds: Rectangle,
        _cursor: crate::core::mouse::Cursor,
    ) -> crate::core::mouse::Interaction {
        crate::core::mouse::Interaction::default()
    }
}

impl<Message, T> Program<Message> for &T
where
    T: Program<Message>,
{
    type State = T::State;
    type Primitive = T::Primitive;

    fn update(
        &self,
        state: &mut Self::State,
        event: &crate::core::event::Event,
        bounds: Rectangle,
        cursor: crate::core::mouse::Cursor,
    ) -> Option<crate::Action<Message>> {
        T::update(self, state, event, bounds, cursor)
    }

    fn draw(
        &self,
        state: &Self::State,
        cursor: crate::core::mouse::Cursor,
        bounds: Rectangle,
    ) -> Self::Primitive {
        T::draw(self, state, cursor, bounds)
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: crate::core::mouse::Cursor,
    ) -> crate::core::mouse::Interaction {
        T::mouse_interaction(self, state, bounds, cursor)
    }
}
