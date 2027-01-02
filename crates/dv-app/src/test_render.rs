//! Pixel tests draw with the system's text and renderer offscreen, at the same scale as the app.

use gpui::{App, AppContext, AssetSource, HeadlessAppContext, IntoElement, PlatformHeadlessRenderer, Render, Styled, Window, canvas, px, size};
use std::sync::Arc;

/// What draws a scene: the system's renderer, or the one that other systems have.
pub type Renderer = fn() -> Box<dyn PlatformHeadlessRenderer>;

/// The renderers there are to test with.
pub fn renderers() -> Vec<Renderer> {
    vec![
        crate::system::renderer,
        #[cfg(feature = "wgpu")]
        || Box::new(gpui_renderer_wgpu::WgpuHeadlessRenderer::new().unwrap()),
    ]
}

pub fn context(renderer: Renderer) -> HeadlessAppContext {
    context_with(renderer, Arc::new(()))
}

/// [`context`], with icons from `assets`.
pub fn context_with(renderer: Renderer, assets: Arc<dyn AssetSource>) -> HeadlessAppContext {
    HeadlessAppContext::with_platform(crate::system::fonts().text_system(), assets, move || Ok(Some(renderer())))
}

/// What `view` looks like in a window of so many points, with their number of pixels each way.
pub fn drawn_by<V: Render>(renderer: Renderer, wide: f32, high: f32, setup: impl FnOnce(&mut App), view: impl FnOnce(&mut Window, &mut App) -> V) -> (image::RgbaImage, f32) {
    let mut cx = context(renderer);
    cx.update(setup);
    let window = cx.open_window(size(px(wide), px(high)), |window, cx| {
        let view = view(window, cx);
        cx.new(|_| view)
    }).unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).unwrap();
    let scale = image.width() as f32 / wide;
    (image, scale)
}

/// All that there is in a window is what this paints.
pub struct Painted<F>(pub F);

impl<F: Fn(&mut Window, &mut App) + Clone + 'static> Render for Painted<F> {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let paint = self.0.clone();
        canvas(|_, _, _| (), move |_, _, window, cx| paint(window, cx)).size_full()
    }
}
