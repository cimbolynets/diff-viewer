//! Pixel tests draw with the system's text and renderer offscreen, at the same scale as the app.

use gpui::{HeadlessAppContext, PlatformHeadlessRenderer};
use std::sync::Arc;

pub fn context(renderer: fn() -> Box<dyn PlatformHeadlessRenderer>) -> HeadlessAppContext {
    HeadlessAppContext::with_platform(crate::system::fonts().text_system(), Arc::new(()), move || Ok(Some(renderer())))
}
