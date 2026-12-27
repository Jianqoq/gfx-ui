use std::{cell::Cell, rc::Rc, sync::Arc};

use rustc_hash::FxHashMap;

use crate::errors::hook_error;
use crate::ids::ElementId;
use crate::scene::event_ctx::EventCtx;
use crate::utils::async_executor::AsyncExecutor;
use crate::{
    build::BuildContext,
    rendering::{backend, profile_overlay},
    text_sys::family::Family,
    window::{platform_window::PlatformWindow, surface_sizes::SurfaceSizes},
};
use cosmic_text::SwashCache;

mod capture;
mod frame;
mod hook_redraw;
mod layout_watch;
mod resources;
use resources::WindowResources;
#[cfg(any(
    all(test, target_os = "windows"),
    all(feature = "native-window-tests", target_os = "macos")
))]
pub(crate) use resources::native_tests::verify as verify_drawing_resources;
#[cfg(any(
    all(test, target_os = "windows"),
    all(feature = "native-window-tests", target_os = "macos")
))]
mod image_tests;
#[cfg(any(
    all(test, target_os = "windows"),
    all(feature = "native-window-tests", target_os = "macos")
))]
pub(crate) use image_tests::verify as verify_resize_images;

pub(crate) use frame::RendererFrame;
use hook_redraw::observe as observe_hook_redraw;
use layout_watch::{
    capture as capture_layout_watches, changed as changed_layout_watches,
    ready_visible as ready_visible_layout_listeners,
};

pub struct Renderer {
    swash_cache: SwashCache,

    resources: WindowResources,

    surface: backend::CanvasSurface,

    profile_overlay: profile_overlay::ProfileOverlayState,
    default_font: Family,
    /// Last logical extent whose post-layout viewport hooks were dispatched.
    prepared_logical_size: (f32, f32),
    /// Last logical extent whose responsive pre-layout viewport hooks were dispatched.
    prepared_pre_layout_size: (f32, f32),
    /// Viewport state of the last frame that reached presentation.
    ///
    /// A different current state identifies the one frame whose native surface is transitioning.
    /// Retained rendering resumes after that frame, once the viewport is stable.
    last_presented_viewport: backend::CanvasSurface,
    has_presented: bool,
    last_overlay_bounds: Option<backend::kurbo::Rect>,

    pub(crate) gpu: crate::rendering::gpu::Gpu,
    // Keep the native window alive until the GPU resources above have been released.
    _window: Arc<PlatformWindow>,
}

pub(crate) struct RendererOptions {
    pub show_profile: bool,
    pub retained: bool,
    pub default_font: Family,
    pub render_config: crate::rendering::config::RenderConfig,
}

impl Renderer {
    pub(crate) fn new(
        window: Arc<PlatformWindow>,
        sizes: SurfaceSizes,
        options: RendererOptions,
    ) -> anyhow::Result<Renderer> {
        let RendererOptions {
            show_profile,
            retained,
            default_font,
            render_config,
        } = options;
        anyhow::ensure!(
            !sizes.is_empty(),
            "cannot initialize GPU rendering for an empty native surface"
        );
        let gpu = crate::rendering::gpu::Gpu::new(window.clone(), sizes.physical(), render_config)?;
        let logical_size = sizes.logical();
        let resources = WindowResources::new(
            &gpu,
            sizes.canvas_surface(),
            retained,
            show_profile,
            render_config.text,
        )?;
        let profile_overlay = gpu.profile_header(show_profile);
        let renderer = Renderer {
            _window: window,
            swash_cache: SwashCache::new(),
            resources,
            surface: sizes.canvas_surface(),
            profile_overlay,
            prepared_logical_size: logical_size,
            prepared_pre_layout_size: logical_size,
            last_presented_viewport: sizes.canvas_surface(),
            has_presented: false,
            last_overlay_bounds: None,
            default_font,
            gpu,
        };

        Ok(renderer)
    }

    pub fn resize_viewport(&mut self, sizes: SurfaceSizes) -> crate::errors::Result<()> {
        if sizes.is_empty() {
            return Err(anyhow::anyhow!(
                "cannot configure GPU rendering for an empty native surface"
            )
            .into());
        }
        self.gpu.check_size(sizes.physical())?;
        self.gpu.resize(sizes.physical())?;
        self.surface = sizes.canvas_surface();
        Ok(())
    }

    fn logical_extent(&self) -> (f32, f32) {
        let (width, height) = self.surface.logical_size();
        (width as f32, height as f32)
    }

    fn viewport_changed_since_present(&self) -> bool {
        self.last_presented_viewport != self.surface
    }

    pub(crate) fn physical_size(&self) -> (u32, u32) {
        self.surface.physical_size()
    }

    /// Read the actual GPU acknowledgement, including a frame whose later readback or UI
    /// publication failed. No viewport is acknowledged before the first successful present.
    pub(crate) fn last_presented_size(&self) -> Option<(u32, u32)> {
        self.has_presented
            .then_some(self.last_presented_viewport.physical_size())
    }

    pub(crate) fn scale_factor(&self) -> f32 {
        self.surface.scale_factor()
    }

    fn render_tileink(
        &mut self,
        font_system: &mut cosmic_text::FontSystem,
        target: crate::rendering::gpu::renderer::Target<'_>,
    ) -> crate::errors::Result<crate::rendering::gpu::renderer::Submission> {
        let submission = self.resources.render(font_system, target)?;
        if let Some(profile) = self.resources.latest_profile() {
            self.profile_overlay.update_frame(profile);
        }
        Ok(submission)
    }
}

#[cfg(feature = "metal")]
impl Drop for Renderer {
    fn drop(&mut self) {
        self.gpu.close();
    }
}

type EventHookSnapshot<Event> =
    crate::scene::event_hooks::HandlerSnapshot<crate::scene::event_hooks::EventHandler<Event>>;

struct HookDispatch<'a, 'build> {
    build_context: &'a mut BuildContext<'build>,
    global_pos: &'a FxHashMap<ElementId, (f32, f32)>,
    layout_global_pos: &'a FxHashMap<ElementId, (f32, f32)>,
    window: &'a PlatformWindow,
    async_executor: &'a AsyncExecutor,
    need_redraw: &'a mut bool,
    redraw_signal: &'a Rc<Cell<bool>>,
}

impl HookDispatch<'_, '_> {
    fn event_context<Event>(&mut self, event: Event) -> EventCtx<'_, Event> {
        EventCtx {
            tree: self.build_context.tree,
            global_pos: self.global_pos,
            layout_global_pos: self.layout_global_pos,
            font_system: self.build_context.font_system,
            default_font: self.build_context.default_font,
            event_hooks: self.build_context.event_hooks,
            command_registry: self.build_context.command_registry,
            motion_manager: self.build_context.motion_manager,
            scene: self.build_context.scene,
            caret_blink_timer: self.build_context.caret_blink_timer,
            window: self.window,
            event,
            remaining_scroll_delta: (0.0, 0.0),
            focus_reveal_translation: peniko::kurbo::Vec2::ZERO,
            click_propagation_stopped: false,
            keyboard_activation_prevented: false,
            activation_cancellation: Default::default(),
            release_click_device: None,
            async_executor: self.async_executor,
            redraw_signal: self.redraw_signal,
        }
    }
}

fn call_hooks<Event, T>(
    dispatch: &mut HookDispatch<'_, '_>,
    hooks: EventHookSnapshot<Event>,
    pending: Vec<T>,
    get_id: fn(&T) -> ElementId,
    callback: fn(&T) -> Event,
    hook_name: &'static str,
) -> anyhow::Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let signal = dispatch.redraw_signal;
    let ((), requested) = observe_hook_redraw(signal, || -> anyhow::Result<()> {
        for item in pending {
            let id = get_id(&item);
            if let Some(list) = hooks.get(&id) {
                for hook in list.callbacks() {
                    hook(&mut dispatch.event_context(callback(&item)))
                        .map_err(|error| hook_error(hook_name, id, error))?;
                }
            }
        }
        Ok(())
    })?;
    *dispatch.need_redraw |= requested;
    Ok(())
}

fn call_hooks_once<Event, T>(
    dispatch: &mut HookDispatch<'_, '_>,
    hooks: EventHookSnapshot<Event>,
    pending: Vec<T>,
    get_id: fn(&T) -> ElementId,
    callback: fn(&T) -> Event,
    hook_name: &'static str,
    retire: fn(&mut BuildContext<'_>),
) -> anyhow::Result<()> {
    let signal = dispatch.redraw_signal;
    let result = observe_hook_redraw(signal, || -> anyhow::Result<()> {
        for item in pending {
            let id = get_id(&item);
            if let Some(list) = hooks.get(&id) {
                for hook in list.once_callbacks() {
                    hook(&mut dispatch.event_context(callback(&item)))
                        .map_err(|error| hook_error(hook_name, id, error))?;
                }
            }
        }
        Ok(())
    });
    drop(hooks);
    retire(dispatch.build_context);
    let ((), requested) = result?;
    *dispatch.need_redraw |= requested;
    Ok(())
}

fn call_all_hooks_once<Event>(
    dispatch: &mut HookDispatch<'_, '_>,
    hooks: EventHookSnapshot<Event>,
    callback: fn(ElementId) -> Event,
    hook_name: &'static str,
    retire: fn(&mut BuildContext<'_>),
) -> anyhow::Result<()> {
    if hooks.is_empty() {
        return Ok(());
    }
    let signal = dispatch.redraw_signal;
    let result = observe_hook_redraw(signal, || {
        try_for_each_failure_total(
            hooks
                .iter()
                .flat_map(|(&id, list)| list.once_callbacks().map(move |hook| (id, hook))),
            |(id, hook)| {
                hook(&mut dispatch.event_context(callback(id)))
                    .map_err(|error| anyhow::Error::from(hook_error(hook_name, id, error)))
            },
        )
    });
    drop(hooks);
    retire(dispatch.build_context);
    let ((), requested) = result?;
    *dispatch.need_redraw |= requested;
    Ok(())
}

fn try_for_each_failure_total<I, F>(items: I, mut visit: F) -> anyhow::Result<()>
where
    I: IntoIterator,
    F: FnMut(I::Item) -> anyhow::Result<()>,
{
    let mut first_error = None;
    for item in items {
        if let Err(error) = visit(item)
            && first_error.is_none()
        {
            first_error = Some(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod hook_failure_tests {
    use super::try_for_each_failure_total;

    // Regression: one failing mount hook used to abort the drained map and permanently discard
    // every remaining one-shot callback in the same successful layout transaction.
    #[test]
    fn failure_total_iteration_runs_every_callback_and_returns_the_first_error() {
        let mut visited = Vec::new();
        let error = try_for_each_failure_total(0..3, |index| {
            visited.push(index);
            if index == 1 {
                Err(anyhow::anyhow!("first failure"))
            } else {
                Ok(())
            }
        })
        .unwrap_err();

        assert_eq!(visited, [0, 1, 2]);
        assert_eq!(error.to_string(), "first failure");
    }
}
