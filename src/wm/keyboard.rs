use smithay::input::keyboard::{Keysym, ModifiersState};

// use super::events::*;
// use super::layout::*;
// use crate::wm::StashArea;
use crate::{
    protocol::{BackendEffect, EventResult},
    wm::{WMEngine, WMState},
};
// use crate::wm::WMState;
// use smithay::utils::{Logical, Point, Size};

impl WMEngine {
    pub fn handle_keypress(
        &mut self,
        modifiers: ModifiersState,
        keysym: Keysym,
        effects: &mut Vec<BackendEffect>,
    ) -> EventResult {
        tracing::info!("press {:?} + {:?}", modifiers, keysym);

        // Strip caps_lock, num_lock etc.
        let mut clean_mods = ModifiersState::default();
        clean_mods.ctrl = modifiers.ctrl;
        clean_mods.alt = modifiers.alt;
        clean_mods.shift = modifiers.shift;
        clean_mods.logo = modifiers.logo;

        // Lowercase the keysym so Shift+key matches what parse_combo stored
        let name = xkbcommon::xkb::keysym_get_name(keysym);
        let clean_sym = {
            let lower =
                xkbcommon::xkb::keysym_from_name(&name, xkbcommon::xkb::KEYSYM_CASE_INSENSITIVE);
            if lower.raw() != xkbcommon::xkb::keysyms::KEY_NoSymbol {
                lower
            } else {
                keysym
            }
        };

        if let Some(action) = self.config.keybinds.get(&(clean_mods, clean_sym)).cloned() {
            self.execute_action(action, effects);
            return EventResult::consumed(std::mem::take(effects));
        }

        match &self.state {
            WMState::Normal { .. } => EventResult::empty_forwarded(),
            _ => EventResult::consumed(Vec::new()),
        }
    }
    pub fn handle_tap(&mut self, keysym: Keysym, effects: &mut Vec<BackendEffect>) -> EventResult {
        tracing::info!("tap {:?}", keysym);

        if keysym == Keysym::Escape {
            if let WMState::StashOpened { .. } = self.state {
                self.toggle_stash(effects);
            }
            if let WMState::WindowSelected { .. } = self.state {
                self.normal_state_under_cursor(effects);
            }
        }
        if let Some(action) = self
            .config
            .keybinds
            .get(&(ModifiersState::default(), keysym))
            .cloned()
        {
            self.execute_action(action, effects);
            return EventResult::consumed(std::mem::take(effects));
        }

        EventResult::empty_forwarded()
    }
}
