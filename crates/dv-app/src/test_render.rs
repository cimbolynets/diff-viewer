//! Pixel tests use the Mac's text system and Metal offscreen, at the same scale as the app.

use gpui::{HeadlessAppContext, PlatformHeadlessRenderer};
use gpui_platform_apple::{AppleTextSystem, metal_renderer::MetalHeadlessRenderer};
use std::sync::Arc;

pub fn context() -> HeadlessAppContext {
    let renderer = || Ok(Some(Box::new(MetalHeadlessRenderer::new()?) as Box<dyn PlatformHeadlessRenderer>));
    HeadlessAppContext::with_platform(Arc::new(AppleTextSystem::new()), Arc::new(()), renderer)
}
