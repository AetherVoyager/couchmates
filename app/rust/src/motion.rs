//! Short animations that egui has no helper for.
use eframe::egui::{Color32, Context, Id};
use std::hash::Hash;

/// Fast at first, then settling, like Flutter's easeOutCubic.
pub fn settle(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

/// How far something has appeared, from 0 to 1, `seconds` after it was first
/// asked about. A new `id` starts over.
pub fn appear(ctx: &Context, id: impl Hash + std::fmt::Debug, seconds: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let id = Id::unique(("appear", Id::unique(id)));
    let since = ctx.data_mut(|d| *d.get_temp_mut_or(id, now));
    let t = ((now - since) as f32 / seconds).clamp(0., 1.);
    if t < 1. {
        ctx.request_repaint();
    }
    settle(t)
}

/// A colour that moves to its new value over `seconds`.
pub fn color(ctx: &Context, id: impl Hash + std::fmt::Debug, target: Color32, seconds: f32) -> Color32 {
    let now = ctx.input(|i| i.time);
    let id = Id::unique(("colour", Id::unique(id)));
    let (mut from, mut to, mut since): (Color32, Color32, f64) =
        ctx.data_mut(|d| *d.get_temp_mut_or(id, (target, target, now)));
    let at = |since: f64| settle((now - since) as f32 / seconds);
    if to != target {
        from = from.lerp_to_gamma(to, at(since));
        (to, since) = (target, now);
        ctx.data_mut(|d| d.insert_temp(id, (from, to, since)));
    }
    let t = at(since);
    if t < 1. && from != to {
        ctx.request_repaint();
    }
    from.lerp_to_gamma(to, t)
}
