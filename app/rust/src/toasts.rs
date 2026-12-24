//! The app's notices: small cards in the top-right corner over every screen,
//! like the Flutter app's toasts.dart. They live on the egui context, so any
//! page or background job can show one. Each leaves after 15 seconds or with
//! its close button, and waits while the pointer is on it.
use crate::{fonts, icons, palette};
use eframe::egui::{
    Area, Color32, Context, CornerRadius, CursorIcon, Id, Order, Rect, Role, Sense, Shadow, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};
use std::sync::{Arc, Mutex};

const LIFE: f32 = 15.;
const FADE: f32 = 0.26;
/// The oldest leaves when more than this many show at once.
const MOST: usize = 4;

#[derive(Clone, Copy)]
enum Tone {
    Info,
    Success,
    Error,
}

struct Toast {
    id: u64,
    tag: String,
    text: String,
    tone: Tone,
    action: String,
    left: f32,
    /// 0 while hidden, 1 once in place.
    shown: f32,
    closing: bool,
}

#[derive(Default)]
struct State {
    next: u64,
    list: Vec<Toast>,
    /// Tags whose button was pressed and not yet picked up.
    taken: Vec<String>,
}

fn state(ctx: &Context) -> Arc<Mutex<State>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<State>>>(Id::unique("toasts")).clone())
}

fn add(ctx: &Context, tone: Tone, tag: &str, text: String, action: &str) {
    let state = state(ctx);
    let mut state = state.lock().unwrap();
    // The same notice again starts its time over instead of stacking up.
    state.list.retain(|t| if tag.is_empty() { t.text != text || !t.tag.is_empty() } else { t.tag != tag });
    state.taken.retain(|t| t != tag);
    let id = state.next;
    state.next += 1;
    state.list.push(Toast {
        id,
        tag: tag.into(),
        text,
        tone,
        action: action.into(),
        left: LIFE,
        shown: 0.,
        closing: false,
    });
    while state.list.len() > MOST {
        state.list.remove(0);
    }
    drop(state);
    ctx.request_repaint();
}

pub fn show(ctx: &Context, text: impl Into<String>) {
    add(ctx, Tone::Info, "", text.into(), "");
}
pub fn success(ctx: &Context, text: impl Into<String>) {
    add(ctx, Tone::Success, "", text.into(), "");
}
pub fn error(ctx: &Context, text: impl Into<String>) {
    add(ctx, Tone::Error, "", text.into(), "");
}

/// A notice with a button. A new one with the same tag replaces it. Pressing
/// the button closes it, and `taken` then answers true once.
pub fn action(ctx: &Context, tag: &str, text: impl Into<String>, button: &str) {
    add(ctx, Tone::Info, tag, text.into(), button);
}
/// Like `action`, for good news.
pub fn offer(ctx: &Context, tag: &str, text: impl Into<String>, button: &str) {
    add(ctx, Tone::Success, tag, text.into(), button);
}
pub fn taken(ctx: &Context, tag: &str) -> bool {
    let state = state(ctx);
    let mut state = state.lock().unwrap();
    let before = state.taken.len();
    state.taken.retain(|t| t != tag);
    state.taken.len() != before
}
/// Close the notice with this tag, such as when it no longer applies.
pub fn dismiss(ctx: &Context, tag: &str) {
    for toast in state(ctx).lock().unwrap().list.iter_mut().filter(|t| t.tag == tag) {
        toast.closing = true;
    }
}
/// Drop everything, such as on sign-out.
pub fn clear(ctx: &Context) {
    *state(ctx).lock().unwrap() = State::default();
}

/// Draw the notices. Called once per frame, after the page.
pub fn draw(ctx: &Context) {
    let state = state(ctx);
    let mut state = state.lock().unwrap();
    if state.list.is_empty() {
        return;
    }
    let screen = ctx.content_rect();
    let width = (screen.width() - 32.).clamp(0., 380.);
    let dt = ctx.input(|i| i.stable_dt).min(0.1);
    let mut y = screen.top() + 16.;
    let mut taken = Vec::new();
    for toast in &mut state.list {
        let at = pos2(screen.right() - 16. - width, y);
        let (height, pressed) = Area::new(Id::unique(("toast", toast.id)))
            .order(Order::Tooltip)
            .fixed_pos(at)
            .constrain(false)
            .show(ctx, |ui| card(ui, toast, width, dt))
            .inner;
        if pressed {
            taken.push(toast.tag.clone());
        }
        y += (height + 10.) * ease(toast.shown);
    }
    state.list.retain(|t| !t.closing || t.shown > 0.);
    state.taken.append(&mut taken);
    ctx.request_repaint();
}

fn ease(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

fn card(ui: &mut Ui, toast: &mut Toast, width: f32, dt: f32) -> (f32, bool) {
    let (icon, tint) = match toast.tone {
        Tone::Info => (icons::NOTIFICATIONS_NONE, palette::accent()),
        Tone::Success => (icons::CHECK_CIRCLE_OUTLINE, palette::SUCCESS),
        Tone::Error => (icons::ERROR_OUTLINE, palette::ERROR),
    };
    let button = (!toast.action.is_empty())
        .then(|| ui.painter().layout_no_wrap(toast.action.clone(), fonts::bold(14.), palette::accent()));
    let side = 40. + button.as_ref().map_or(0., |g| g.size().x + 32.);
    let text = ui.painter().layout(toast.text.clone(), fonts::body(14.), Color32::WHITE, width - 46. - side);
    let height = (text.size().y + 32.).max(56.);
    let goal = if toast.closing { 0. } else { 1. };
    toast.shown += (goal - toast.shown).clamp(-dt / FADE, dt / FADE);
    let ease = ease(toast.shown);
    ui.set_opacity(ease);

    let (space, card) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let r = space.translate(vec2((1. - ease) * width * 0.15, 0.));
    let p = ui.painter().clone();
    let shadow = Shadow { offset: [0, 5], blur: 18, spread: 0, color: Color32::from_black_alpha(130) };
    p.add(shadow.as_shape(r, 12));
    p.rect(r, 12, palette::CARD, (1., palette::OUTLINE), StrokeKind::Inside);
    icons::paint(&p, pos2(r.left() + 24., r.center().y), 20., icon, tint);
    p.galley(pos2(r.left() + 46., r.center().y - text.size().y / 2.), text, Color32::WHITE);

    let mut pressed = false;
    let mut held = card.contains_pointer();
    if let Some(label) = button {
        let area = Rect::from_center_size(
            pos2(r.right() - 44. - label.size().x / 2. - 10., r.center().y),
            label.size() + vec2(20., 14.),
        );
        let hit =
            ui.interact(area, ui.scope_id().with("action"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, &toast.action));
        held |= hit.hovered();
        if hit.hovered() || hit.has_focus() {
            p.rect_filled(area, palette::RADIUS, palette::faded(palette::accent(), 0.12));
        }
        p.galley(area.center() - label.size() / 2., label, Color32::WHITE);
        if hit.clicked() && !toast.closing {
            pressed = true;
            toast.closing = true;
        }
    }
    let spot = Rect::from_center_size(pos2(r.right() - 20., r.center().y), vec2(32., 32.));
    let hit = ui.interact(spot, ui.scope_id().with("close"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close"));
    held |= hit.hovered();
    let ink = if hit.hovered() || hit.has_focus() { Color32::WHITE } else { palette::MUTED };
    icons::paint(&p, spot.center(), 18., icons::CLOSE, ink);
    if hit.clicked() {
        toast.closing = true;
    }

    // Time left, in the notice's colour.
    if !held && !toast.closing {
        toast.left -= dt;
        toast.closing = toast.left <= 0.;
    }
    let bar = r.with_max_x(r.left() + r.width() * (toast.left / LIFE).max(0.));
    p.with_clip_rect(bar.with_min_y(r.bottom() - 2.)).rect_filled(r, CornerRadius::same(12), palette::faded(tint, 0.7));
    (height, pressed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &Context) {
        let mut output = ctx.run_ui(eframe::egui::RawInput::default(), |ui| draw(ui.ctx()));
        output.textures_delta.clear();
    }
    fn texts(ctx: &Context) -> Vec<String> {
        state(ctx).lock().unwrap().list.iter().map(|t| t.text.clone()).collect()
    }

    #[test]
    fn newest_four_stay_and_tags_replace() {
        let ctx = Context::default();
        fonts::install(&ctx);
        for i in 0..6 {
            show(&ctx, i.to_string());
        }
        assert_eq!(texts(&ctx), ["2", "3", "4", "5"]);
        clear(&ctx);
        action(&ctx, "join", "Sam wants to join", "Let in");
        action(&ctx, "join", "Alex wants to join", "Let in");
        error(&ctx, "Offline");
        error(&ctx, "Offline");
        assert_eq!(texts(&ctx), ["Alex wants to join", "Offline"]);
        assert!(!taken(&ctx, "join"));
        dismiss(&ctx, "join");
        for _ in 0..60 {
            frame(&ctx);
        }
        assert_eq!(texts(&ctx), ["Offline"]);
    }
}
