//! The avatars of the agents registered with `dv agents`.

use dv_core::agents::{Agents, same};
use gpui::{App, Global, RenderImage};
use std::path::Path;
use std::sync::Arc;

#[derive(Default)]
struct Avatars {
    /// Names and avatars, of those that have one.
    all: Vec<(String, Arc<RenderImage>)>,
    /// Bumped by every read: one that a later read overtook is dropped.
    generation: u64,
}

impl Global for Avatars {}

/// Reads them again (at the start, and when a `dv agents` command changed them).
pub fn load(cx: &mut App) {
    let agents = Agents::open(&crate::persist::dir());
    let state = cx.default_global::<Avatars>();
    state.generation += 1;
    let generation = state.generation;
    cx.spawn(async move |cx| {
        let avatars = cx
            .background_executor()
            .spawn(async move {
                let all = agents.list().unwrap_or_else(|e| {
                    eprintln!("dv: {e}");
                    Vec::new()
                });
                all.into_iter().filter_map(|a| Some((read(&agents.avatar(&a)?)?, a.name))).map(|(i, n)| (n, i)).collect()
            })
            .await;
        cx.update(|cx| {
            let state = cx.default_global::<Avatars>();
            if state.generation != generation {
                return;
            }
            for (_, old) in std::mem::replace(&mut state.all, avatars) {
                cx.drop_image(old, None);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The avatar of the agent called `name`.
pub fn avatar(name: &str, cx: &App) -> Option<Arc<RenderImage>> {
    cx.try_global::<Avatars>()?.all.iter().find(|(n, _)| same(n, name)).map(|(_, i)| i.clone())
}

fn read(path: &Path) -> Option<Arc<RenderImage>> {
    let mut image = image::open(path).ok()?.to_rgba8();
    // The order GPUI takes.
    image.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
}
