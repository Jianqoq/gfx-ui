use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{
    Color,
    build::Widget,
    elements::build::WidgetInit,
    input::ModifiersState,
    rendering::{capture::CaptureSize, screenshot::Screenshot},
    text_sys::family::Family,
    ui::UI,
    utils::{async_executor::AsyncExecutor, flags::window::WindowFlags},
    window::{
        automation::{AutomationScenario, UiAutomation},
        frame_coordinator::FrameCoordinator,
        platform_event_loop::EventLoopHandle,
        platform_window::{PlatformWindow, PlatformWindowId, PlatformWindowOptions},
        surface_sizes::SurfaceSizes,
    },
};
use fxhash::FxHashMap;

mod tasks;
use tasks::Task;

pub struct Window<W: Widget + WidgetInit> {
    pub(crate) config: WindowConfig,
    pub(crate) state: Option<Box<WindowState<W>>>,
    last_window_id: Option<PlatformWindowId>,
    tasks: FxHashMap<usize, Task>,
    fonts: Vec<cosmic_text::fontdb::Source>,
    devtools_session: Option<crate::devtools::DevtoolsSession>,
}

impl<W: Widget + WidgetInit + 'static> Window<W> {
    /// Stage configuration; native and renderer errors are reported when the window opens.
    pub fn new(app_config: WindowConfig) -> Self {
        Self {
            config: app_config,
            state: None,
            last_window_id: None,
            tasks: FxHashMap::default(),
            fonts: Vec::new(),
            devtools_session: None,
        }
    }

    /// Append embedded font bytes to the window font database.
    pub fn load_fonts(mut self, fonts: &[&[u8]]) -> Self {
        self.fonts.extend(
            fonts.iter().map(|font| {
                cosmic_text::fontdb::Source::Binary(std::sync::Arc::new(font.to_vec()))
            }),
        );
        self
    }

    /// Load requested font files, preserving IO errors and the offending path.
    ///
    /// System-font discovery remains independent of explicitly requested assets.
    pub fn load_font_files(mut self, paths: &[&std::path::Path]) -> anyhow::Result<Self> {
        for path in paths {
            let bytes = std::fs::read(path).map_err(|error| {
                anyhow::Error::new(error).context(format!("load font '{}'", path.display()))
            })?;
            self.fonts
                .push(cosmic_text::fontdb::Source::Binary(Arc::new(bytes)));
        }
        Ok(self)
    }

    pub(crate) fn is_open_on_start(&self) -> bool {
        self.config.flags.open_on_start()
    }

    /// Run a reusable named automation scenario whenever this window opens.
    pub fn spawn_automation_scenario(self, task_id: usize, scenario: AutomationScenario) -> Self {
        self.spawn_automation_task(task_id, move |automation| {
            let scenario = scenario.clone();
            async move {
                scenario.run(automation).await?;
                Ok(())
            }
        })
    }

    /// Run a scenario as an application test, closing its window on success and returning a
    /// scenario failure from [`AppRunner::run`](crate::app::AppRunner::run).
    pub fn spawn_automation_test(self, task_id: usize, scenario: AutomationScenario) -> Self {
        self.spawn_automation_task(task_id, move |automation| {
            let scenario = scenario.clone();
            async move {
                let result = scenario.run(automation.clone()).await;
                automation.finish_scenario(result)?;
                Ok(())
            }
        })
    }

    pub fn is_open(&self) -> bool {
        self.state.is_some()
    }

    pub(crate) fn attach_devtools(&mut self, session: crate::devtools::DevtoolsSession) {
        if self.devtools_session.is_some() {
            return;
        }
        self.devtools_session = Some(session.clone());
        if let Some(state) = self.state.as_mut() {
            state.ui.enable_devtools(session);
        }
    }

    pub(crate) fn detach_devtools(&mut self) -> crate::errors::Result<()>
    where
        W: crate::build::WidgetTraceCollect,
    {
        self.devtools_session = None;
        if let Some(state) = self.state.as_mut() {
            state.ui.disable_devtools()?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn has_devtools_session(&self) -> bool {
        self.devtools_session.is_some()
    }

    pub fn id(&self) -> Option<PlatformWindowId> {
        self.state.as_ref().map(|state| state.window.id())
    }

    /// Executor for the current open lifetime. Closing or dropping the window cancels this
    /// scope, including retained executor clones. Reopening creates a fresh child scope.
    pub fn async_executor(&self) -> Option<&AsyncExecutor> {
        self.state.as_ref().map(|state| &state.async_executor)
    }

    /// Return a cloneable automation driver while the window is open.
    pub fn automation(&self) -> Option<UiAutomation> {
        self.state.as_ref().map(|state| {
            state
                .async_executor
                .sender()
                .ui_automation(state.window.id())
        })
    }

    pub fn is_window_id(&self, target_id: PlatformWindowId) -> bool {
        self.id().is_some_and(|id| id == target_id)
            || self.last_window_id.is_some_and(|id| id == target_id)
    }

    pub fn init(
        &mut self,
        event_loop: &EventLoopHandle,
        async_executor: &AsyncExecutor,
        args: W::Args<'_>,
    ) -> anyhow::Result<()>
    where
        W: crate::build::FrameWidget,
    {
        if self.is_open_on_start() {
            self.open(event_loop, async_executor, args)?;
        }
        Ok(())
    }

    pub fn open(
        &mut self,
        event_loop: &EventLoopHandle,
        async_executor: &AsyncExecutor,
        args: W::Args<'_>,
    ) -> anyhow::Result<()>
    where
        W: crate::build::FrameWidget,
    {
        if self.state.is_some() {
            return Ok(());
        }
        let mut state = WindowState::create(
            &self.config,
            &self.fonts,
            event_loop,
            self.config.open_pos,
            async_executor,
            self.devtools_session.clone(),
        )?;
        self.last_window_id = Some(state.window.id());
        state.ui.init_widget(args)?;
        crate::window::frame_transaction::render_frame(&mut state, Instant::now())?;
        // Showing an HWND invalidates its DWM backing even if GPU content was presented while
        // hidden. Pipelines are warm now, so immediately replace that transient background
        // with a cheap complete frame before returning control to the event loop.
        state.window.show()?;
        crate::window::frame_transaction::render_frame(&mut state, Instant::now())?;
        if !self.tasks.is_empty() {
            let automation = state
                .async_executor
                .sender()
                .ui_automation(state.window.id());
            for (&task_id, task) in &mut self.tasks {
                task.launch(task_id, &state.async_executor, automation.clone());
            }
        }
        self.state = Some(state);
        Ok(())
    }

    pub fn close(&mut self) {
        if let Some(state) = self.state.take()
            && let Ok(pos) = state.window.outer_position()
        {
            self.config.open_pos = Some((pos.x, pos.y));
        }
    }

    pub fn get_widget_mut(&mut self) -> Option<&mut W> {
        if let Some(state) = self.state.as_mut()
            && let Some(widget) = state.ui.root_widget.as_mut()
        {
            return Some(widget);
        }
        None
    }

    pub fn get_ui_mut(&mut self) -> Option<&mut UI<W>> {
        if let Some(state) = self.state.as_mut() {
            return Some(&mut state.ui);
        }
        None
    }

    /// Build and render an independent widget tree into an RGBA image.
    ///
    /// The capture shares this window's GPU device, fonts, and pipeline cache, but owns separate
    /// layout, scene, interaction, and animation state. It cannot move or mutate the visible tree.
    pub fn capture_widget<C: Widget>(
        &mut self,
        size: CaptureSize,
        build: impl FnOnce(&mut crate::build::BuildContext<'_>) -> crate::errors::Result<Box<C>>,
    ) -> anyhow::Result<Screenshot> {
        let state = self
            .state
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("window is not open"))?;
        state
            .ui
            .capture_widget(size, build, &state.async_executor)
            .map_err(Into::into)
    }

    pub fn request_redraw(&mut self) -> bool {
        if let Some(state) = self.state.as_mut() {
            state
                .async_executor
                .sender()
                .request_redraw(state.window.id());
            true
        } else {
            false
        }
    }
}

pub struct WindowConfig {
    /// Align built-in UI surfaces, text and SVGs to physical pixels by default.
    /// Data canvases retain exact geometry; individual widgets can override this paint policy.
    pub pixel_align: bool,
    /// Override application presentation policy for this window; renderer selection remains application-wide.
    pub presentation: Option<crate::rendering::config::PresentationConfig>,
    pub title: String,
    /// Requested inner width in physical pixels. Leave both dimensions zero for the OS default.
    pub width: u32,
    /// Requested inner height in physical pixels. Leave both dimensions zero for the OS default.
    pub height: u32,
    /// Initial client size in logical points. When set, width and height must be zero.
    pub logical_size: Option<(u32, u32)>,
    /// Minimum inner width in physical pixels. Zero keeps the platform minimum.
    pub min_width: u32,
    /// Minimum inner height in physical pixels. Zero keeps the platform minimum.
    pub min_height: u32,
    pub flags: WindowFlags,
    pub base_color: Color,
    pub open_pos: Option<(i32, i32)>,
    /// Default font family for UI text and debug overlays. Must be [`Some`] before the window
    /// opens; [`Default`] intentionally leaves it unset so applications choose explicitly. Load
    /// matching faces via [`Window::load_fonts`] or [`Window::load_font_files`].
    pub default_font: Option<Family>,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            // Resting UI glyphs must not be bilinearly resampled after fractional layout.
            // This fits paint only; callers can opt out for continuously transformed content.
            pixel_align: true,
            presentation: None,
            title: "".to_string(),
            width: 0,
            height: 0,
            logical_size: None,
            min_width: 0,
            min_height: 0,
            flags: WindowFlags::default(),
            base_color: Color::default(),
            open_pos: None,
            // Force applications to choose a family rather than silently depending on a
            // platform-specific fallback. Window creation reports a configuration error if this
            // remains unset.
            default_font: None,
        }
    }
}

impl WindowConfig {
    fn validate_size(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            (self.width == 0) == (self.height == 0),
            "initial physical size must specify both positive dimensions or neither"
        );
        anyhow::ensure!(
            self.logical_size
                .is_none_or(|(w, h)| w > 0 && h > 0 && self.width == 0 && self.height == 0),
            "logical_size must be positive and cannot be combined with physical width/height"
        );
        Ok(())
    }
    fn initial_physical_size(&self) -> Option<(u32, u32)> {
        (self.width != 0 && self.height != 0).then_some((
            self.width.max(self.min_width),
            self.height.max(self.min_height),
        ))
    }

    fn minimum_physical_size(&self) -> (u32, u32) {
        (self.min_width, self.min_height)
    }
}

pub(crate) struct WindowState<W: Widget> {
    pub(crate) window: Arc<PlatformWindow>,
    pub(crate) ui: Box<UI<W>>,
    pub(crate) frame_interval: Duration,
    pub(crate) last_frame_time: Instant,
    pub(crate) modifiers_state: ModifiersState,
    /// Latest controller-client size awaiting layout/offscreen resize. Native resize events may
    /// outpace redraws, so only the newest size is applied before the next presented frame.
    pub(crate) pending_viewport_resize: Option<SurfaceSizes>,
    pub(crate) frame_coordinator: FrameCoordinator,
    pub(crate) async_executor: AsyncExecutor,
}

impl<W: Widget> Drop for WindowState<W> {
    fn drop(&mut self) {
        // Tie cancellation to the actual lifetime, covering close, direct owner drop and a
        // failed initialization. Cancelling a clone of the application executor killed siblings.
        self.async_executor.global_cancel_token().cancel();
    }
}

impl<W: Widget + WidgetInit + 'static> WindowState<W> {
    pub fn create(
        config: &WindowConfig,
        fonts: &[cosmic_text::fontdb::Source],
        event_loop: &EventLoopHandle,
        open_pos: Option<(i32, i32)>,
        parent_executor: &AsyncExecutor,
        devtools_session: Option<crate::devtools::DevtoolsSession>,
    ) -> anyhow::Result<Box<Self>> {
        use crate::window::ui::{UIBuilder, WindowRenderConfig};

        config.validate_size()?;
        let window = PlatformWindow::create(
            event_loop,
            PlatformWindowOptions {
                title: &config.title,
                inner_size: config.initial_physical_size(),
                minimum_inner_size: config.minimum_physical_size(),
                position: open_pos,
                resizable: config.flags.resizable(),
                transparent: config.flags.transparent(),
                custom_title_bar: config.flags.hide_title_bar(),
                always_on_top: config.flags.always_on_top(),
            },
        )?;
        #[cfg(target_os = "windows")]
        {
            if config.flags.hide_title_bar() {
                use crate::window::title_bar::hide_title_bar;

                hide_title_bar(&window)?;
            }
        }

        if let Some((width, height)) = config.logical_size {
            let (width, height) =
                super::surface_sizes::physical_extent((width, height), window.scale_factor()?)
                    .ok_or_else(|| {
                        anyhow::anyhow!("logical window extent overflows physical pixels")
                    })?;
            window.request_inner_size((width, height))?;
        }
        #[cfg(target_os = "macos")]
        window.prepare_initial_frame(open_pos.is_none());
        let refresh_hz = window.refresh_rate_hz()?;
        let frame_interval = super::native_window::frame_interval_for_rate(refresh_hz)?;
        log::info!("window refresh scheduler initialized at {refresh_hz:.3} Hz");
        let sizes = window.surface_sizes()?;
        let show_profile = config.flags.profile();
        let default_font = config.default_font;
        let retained = config.flags.retain();
        let ui_builder_future = Box::pin(UIBuilder::new_for_window_boxed(
            window.clone(),
            sizes,
            fonts,
            WindowRenderConfig {
                show_profile,
                retained,
                default_font,
                render_config: crate::rendering::config::RenderConfig {
                    presentation: config
                        .presentation
                        .unwrap_or(event_loop.render_config.presentation),
                    ..event_loop.render_config
                },
            },
        ));
        let mut ui_builder = pollster::block_on(ui_builder_future)?;
        let mut build_context = ui_builder.build_context();
        build_context.set_pixel_align(config.pixel_align);
        let root_widget = W::build(&mut build_context)?;
        #[allow(unused_mut)]
        let mut ui = ui_builder.build_boxed(Duration::from_millis(500), root_widget);
        if let Some(session) = devtools_session {
            ui.enable_devtools(session);
        }
        Ok(Box::new(WindowState {
            window,
            ui,
            frame_interval,
            last_frame_time: Instant::now(),
            modifiers_state: ModifiersState::default(),
            pending_viewport_resize: None,
            frame_coordinator: FrameCoordinator::default(),
            async_executor: parent_executor.child_scope(),
        }))
    }

    pub(crate) fn refresh_frame_interval(&mut self) -> anyhow::Result<()> {
        let refresh_hz = self.window.refresh_rate_hz()?;
        let interval = super::native_window::frame_interval_for_rate(refresh_hz)?;
        if interval == self.frame_interval {
            return Ok(());
        }
        self.frame_interval = interval;
        self.last_frame_time = Instant::now();
        log::info!("window refresh scheduler updated to {refresh_hz:.3} Hz");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn logical_initial_size_rejects_zero_and_conflicting_physical_dimensions() {
        let mut config = super::WindowConfig {
            logical_size: Some((640, 480)),
            ..Default::default()
        };
        assert!(config.validate_size().is_ok());
        config.width = 640;
        assert!(config.validate_size().is_err());
        config.width = 0;
        config.logical_size = Some((0, 480));
        assert!(config.validate_size().is_err());
    }

    use super::*;

    #[test]
    fn default_window_config_enables_crisp_ui_paint_without_changing_layout_policy() {
        assert!(WindowConfig::default().pixel_align);
    }

    #[test]
    fn default_window_config_requires_an_explicit_font_family() {
        assert_eq!(WindowConfig::default().default_font, None);
    }

    #[test]
    fn configured_initial_size_is_passed_to_native_window_as_physical_pixels() {
        let config = WindowConfig {
            width: 1470,
            height: 1418,
            ..Default::default()
        };

        assert_eq!(config.initial_physical_size(), Some((1470, 1418)));
    }

    #[test]
    fn incomplete_initial_physical_size_is_rejected() {
        let config = WindowConfig {
            width: 1470,
            ..Default::default()
        };

        assert!(config.validate_size().is_err());
    }

    #[test]
    fn configured_initial_size_cannot_start_below_the_minimum_inner_size() {
        let config = WindowConfig {
            width: 640,
            height: 360,
            min_width: 720,
            min_height: 480,
            ..Default::default()
        };

        assert_eq!(config.initial_physical_size(), Some((720, 480)));
        assert_eq!(config.minimum_physical_size(), (720, 480));
    }

    #[test]
    fn open_window_state_keeps_the_renderer_and_widget_tree_off_the_call_stack() {
        // Complex application roots can exhaust the default Windows main-thread stack when the
        // renderer/UI payload is returned inline from WindowState::create. Keep this handle small;
        // the Gallery readiness smoke test exercises the complete native construction path.
        assert!(std::mem::size_of::<WindowState<crate::elements::Rect>>() < 1024);
        assert!(
            std::mem::size_of::<Option<Box<WindowState<crate::elements::Rect>>>>()
                <= std::mem::size_of::<usize>()
        );
    }
}

#[cfg(test)]
mod construction_tests;
