//! Push-to-talk: holding a key anywhere in the app, except while typing.
use super::choices::{Choices, label, reserved};
use crate::{buttons, cards, dialog, fonts, form::Tile, icons, palette};
use eframe::egui::{Color32, Context, Event, Id, Key, Ui};

/// Whether the talk key is held.
#[derive(Default)]
pub(super) struct Held(bool);

impl Held {
    /// Look at this frame's keys. The player and pages don't see the talk key
    /// while it is held, so its repeats don't bring up the player's controls.
    pub(super) fn update(&mut self, ctx: &Context, key: Key) -> bool {
        let typing = ctx.text_edit_focused();
        let was = self.0;
        ctx.input_mut(|i| {
            // The key-up may never arrive once the window loses focus.
            self.0 = i.focused && i.key_down(key) && (was || i.key_pressed(key) && !typing);
            if (was || self.0) && !typing {
                i.events
                    .retain(|e| !matches!(e, Event::Text(_)) && !matches!(e, Event::Key { key: k, .. } if *k == key));
            }
        });
        self.0
    }
}

/// The row that shows the talk key, and the dialog that changes it.
pub(super) fn picker(ui: &mut Ui, choices: &mut Choices) {
    let ctx = ui.ctx().clone();
    // What the open dialog last said about a key. None while it is closed.
    let id = Id::unique("talk-key");
    let current = label(choices.talk_key());
    let note = format!("Hold {current} anywhere in Couchmates, except while typing. Click to change.");
    if Tile::new("Push-to-talk key").icon(icons::KEYBOARD).note(&note).click().show(ui).clicked() {
        ctx.data_mut(|d| d.insert_temp(id, Some(String::new())));
        // Enter or Space on the row must not count as the answer.
        return;
    }
    let Some(mut problem) = ctx.data(|d| d.get_temp::<Option<String>>(id)).flatten() else { return };
    let pressed = ctx.input_mut(|i| {
        let pressed = i.events.iter().find_map(|e| match e {
            Event::Key { key, pressed: true, repeat: false, .. } if *key != Key::Escape => Some(*key),
            _ => None,
        });
        i.events.retain(|e| !matches!(e, Event::Key { key, .. } if *key != Key::Escape));
        pressed
    });
    let mut done = false;
    match pressed {
        Some(key) if reserved(key) => problem = format!("{} is already used. Pick another.", label(key)),
        Some(key) => {
            choices.key = key.name().into();
            done = true;
        }
        None => {}
    }
    done |= dialog::show(&ctx, "talk-key", "Push-to-talk key", 400., |ui| {
        dialog::body(ui, |ui| {
            let text = "Press the key you want to hold while talking. Esc cancels.";
            cards::paragraph(ui, text, fonts::body(14.), Color32::WHITE, 0, 1.43);
            if !problem.is_empty() {
                ui.add_space(12.);
                cards::paragraph(ui, &problem, fonts::body(14.), palette::ERROR, 0, 1.43);
            }
        });
        dialog::buttons(ui, |ui| done |= buttons::text(ui, None, "Cancel", palette::accent()).clicked());
    });
    ctx.data_mut(|d| d.insert_temp(id, (!done).then_some(problem)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Modifiers, RawInput, TextEdit};

    fn press(key: Key, pressed: bool) -> Event {
        Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
    }
    fn frame(ctx: &Context, focused: bool, events: Vec<Event>, add: impl FnMut(&mut Ui)) {
        let mut output = ctx.run_ui(RawInput { focused, events, ..Default::default() }, add);
        output.textures_delta.clear();
    }

    #[test]
    fn the_mic_opens_while_the_key_is_held() {
        let ctx = Context::default();
        let mut held = Held::default();
        let mut step = |focused, events| {
            let mut out = (false, 0);
            frame(&ctx, focused, events, |ui| {
                out = (held.update(ui.ctx(), Key::Backtick), ui.input(|i| i.events.len()));
            });
            out
        };
        assert_eq!(step(true, vec![press(Key::V, true)]), (false, 1));
        // Nothing else sees the talk key or what it types.
        assert_eq!(step(true, vec![press(Key::Backtick, true), Event::Text("`".into())]), (true, 0));
        assert_eq!(step(true, vec![]), (true, 0));
        assert_eq!(step(true, vec![press(Key::Backtick, false)]), (false, 0));
        // Switching to another window lets go.
        assert!(step(true, vec![press(Key::Backtick, true)]).0);
        assert!(!step(false, vec![Event::WindowFocused(false)]).0);
        assert!(!step(true, vec![Event::WindowFocused(true)]).0);
    }

    #[test]
    fn typing_does_not_talk() {
        let ctx = Context::default();
        let (mut held, mut text) = (Held::default(), String::new());
        for i in 0..4 {
            let events = if i == 2 { vec![press(Key::Backtick, true), Event::Text("`".into())] } else { vec![] };
            frame(&ctx, true, events, |ui| {
                assert!(!held.update(ui.ctx(), Key::Backtick));
                ui.add(TextEdit::singleline(&mut text)).request_focus();
            });
        }
        assert_eq!(text, "`");
    }

    #[test]
    fn the_picker_refuses_player_keys_and_takes_the_next_key() {
        let ctx = Context::default();
        crate::fonts::install(&ctx);
        let id = Id::unique("talk-key");
        ctx.data_mut(|d| d.insert_temp(id, Some(String::new())));
        let mut choices = Choices::default();
        let open = || ctx.data(|d| d.get_temp::<Option<String>>(id)).flatten();
        frame(&ctx, true, vec![], |ui| picker(ui, &mut choices));
        frame(&ctx, true, vec![press(Key::M, true)], |ui| picker(ui, &mut choices));
        assert_eq!(open().as_deref(), Some("M is already used. Pick another."));
        frame(&ctx, true, vec![press(Key::V, true)], |ui| picker(ui, &mut choices));
        assert_eq!((choices.talk_key(), open()), (Key::V, None));
    }
}
