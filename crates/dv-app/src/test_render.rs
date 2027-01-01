//! Pixel tests draw with the system's text and renderer offscreen, at the same scale as the app.

use gpui::{AssetSource, HeadlessAppContext, PlatformHeadlessRenderer};
use std::sync::Arc;

pub fn context(renderer: fn() -> Box<dyn PlatformHeadlessRenderer>) -> HeadlessAppContext {
    context_with(renderer, Arc::new(()))
}

/// [`context`], with icons from `assets`.
pub fn context_with(renderer: fn() -> Box<dyn PlatformHeadlessRenderer>, assets: Arc<dyn AssetSource>) -> HeadlessAppContext {
    HeadlessAppContext::with_platform(crate::system::fonts().text_system(), assets, move || Ok(Some(renderer())))
}
