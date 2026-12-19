pub mod actions;
pub mod animation;
pub mod config;
pub mod keyboard;
pub mod layout;
pub mod mouse;
pub mod rebound;
pub mod rect;
pub mod render;
pub mod svg;
pub mod text;

use crate::protocol::*;
use crate::wm::actions::WMAction;
use crate::wm::animation::AnimationManager;
use crate::wm::config::WMConfig;
use crate::wm::rect::RectRenderer;
use crate::wm::svg::SvgRenderer;
use crate::wm::text::TextRenderer;
use crate::{backend::shell::WindowElement, wm::rebound::Edge};
use layout::*;
use rebound::Rebound;
use smithay::utils::{Logical, Point, Rectangle, Size};

use smithay::input::keyboard::ModifiersState;
use xkbcommon::xkb::keysyms;

use std::path::PathBuf;

fn get_config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;

    Some(base.join("stashwm").join("config.ccl"))
}

fn load_config() -> WMConfig {
    let mut config = WMConfig::new();
    let mut loaded = false;

    if let Some(path) = get_config_path() {
        // Auto create config on first boot
        if !path.exists() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, include_str!("../../resources/default.ccl"));
            tracing::info!("Created default config at: {:?}", path);
        }
        // Parse the file on disk
        if let Ok(content) = std::fs::read_to_string(&path) {
            config.parse(&content);
            loaded = true;
        }
    }
    if !loaded {
        tracing::warn!("Couldn't load config file.");
    }

    if config.keybinds.is_empty() {
        tracing::warn!("Keybinds map is empty, super+shift+e to exit.");
        let mut mods = ModifiersState::default();
        mods.logo = true;
        mods.shift = true;
        config
            .keybinds
            .insert((mods, keysyms::KEY_E.into()), WMAction::Quit);
    }

    config
}

#[derive(Debug, Clone, PartialEq)]
pub enum StashArea {
    Outside,
    Background,
    Preview(WindowElement),
    PreviewClose(WindowElement),
    CloseAll,
    RestoreAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionButton {
    Minimize,
    Maximize,
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WMState {
    Normal {
        active_window: Option<WindowElement>,
    },
    WindowSelected {
        window: WindowElement,
        hovered_window: Option<WindowElement>,
        hovered_button: Option<ActionButton>,
    },
    StashOpened {
        mouse_area: StashArea,
    },
}

#[derive(Debug)]
pub struct WMEngine {
    pub screen_size: Size<i32, Logical>,
    pub visible_windows: Vec<WindowElement>,
    pub visible_rects: Vec<Rectangle<i32, Logical>>,
    pub stashed_windows: Vec<WindowElement>,
    pub state: WMState,
    pub config: WMConfig,
    pub text: TextRenderer,
    pub svg: SvgRenderer,
    pub rect: RectRenderer,
    pub anim: AnimationManager,
    rebound: Rebound,
    last_pointer_pos: Point<i32, Logical>,
}

impl WMEngine {
    pub fn new(screen_size: Size<i32, Logical>) -> Self {
        let config = load_config();
        tracing::info!("Config:\n {:?}", config);

        Self {
            screen_size,
            visible_windows: Vec::new(),
            visible_rects: Vec::new(),
            stashed_windows: Vec::new(),
            state: WMState::Normal {
                active_window: None,
            },
            config,
            text: TextRenderer::new(),
            svg: SvgRenderer::new(),
            rect: RectRenderer::new(),
            anim: AnimationManager::new(),
            rebound: Rebound::new(),
            last_pointer_pos: Point::new(0, 0),
        }
    }

    pub fn handle_event(&mut self, event: BackendEvent) -> EventResult {
        let mut effects = Vec::new();

        match event {
            BackendEvent::Initialized => {
                for action in std::mem::take(&mut self.config.start_actions) {
                    self.execute_action(action, &mut effects);
                }
                EventResult::forwarded(effects)
            }
            BackendEvent::ScreenResized(size) => {
                self.screen_size = size;
                self.recompute_layout(&mut effects);
                EventResult::forwarded(effects)
            }
            BackendEvent::WindowCreated(window) => {
                self.visible_windows.push(window.clone());
                self.recompute_layout(&mut effects);
                if let WMState::Normal { .. } = self.state {
                    self.move_cursor_to_window(window, &mut effects);
                }
                EventResult::forwarded(effects)
            }
            BackendEvent::WindowDestroyed(window) => {
                self.visible_windows.retain(|w| w != &window);
                self.stashed_windows.retain(|w| w != &window);
                self.recompute_layout(&mut effects);
                if let WMState::WindowSelected { window: sel, .. } = &self.state {
                    if sel == &window {
                        self.normal_state_under_cursor(&mut effects);
                    }
                } else if let WMState::Normal { .. } = self.state {
                    self.normal_state_under_cursor(&mut effects);
                }
                EventResult::forwarded(effects)
            }
            BackendEvent::PointerMoved { pos, time } => {
                let pixel_pos = pos.to_i32_round();
                self.last_pointer_pos = pixel_pos;
                self.handle_pointer_motion(pixel_pos, time, &mut effects)
            }
            BackendEvent::PointerButton {
                button,
                pressed,
                pos,
                time,
            } => {
                let pixel_pos = pos.to_i32_round();
                self.last_pointer_pos = pixel_pos;
                self.handle_pointer_button(button, pressed, pixel_pos, time, &mut effects)
            }
            BackendEvent::KeyPress { modifiers, keysym } => {
                self.handle_keypress(modifiers, keysym, &mut effects)
            }
            BackendEvent::KeyTap(keysym) => self.handle_tap(keysym, &mut effects),
        }
    }

    pub fn execute_action(&mut self, action: WMAction, effects: &mut Vec<BackendEffect>) {
        match action {
            WMAction::Close => {
                if let Some(window) = self.get_current_window() {
                    self.close_window(window, effects);
                }
            }
            WMAction::Minimize => {
                if let Some(window) = self.get_current_window() {
                    self.minimize_window(window, effects);
                }
            }
            WMAction::Maximize => {
                if let Some(window) = self.get_current_window() {
                    self.maximize_window(window, effects);
                }
            }
            WMAction::SwapMaster => {
                if let Some(cur) = self.get_current_window() {
                    let idx = if self.visible_windows.first() == Some(&cur) { 1 } else { 0 };
                    if let Some(target) = self.visible_windows.get(idx).cloned() {
                        self.swap_windows(cur.clone(), target, effects);
                        self.move_cursor_to_window(cur, effects);
                    }
                }
            }
            WMAction::FocusMaster => {
                if let Some(master) = self.visible_windows.first().cloned() {
                    if self.get_current_window().as_ref() != Some(&master) {
                        self.move_cursor_to_window(master, effects);
                    }
                }
            }
            WMAction::FocusNext | WMAction::FocusPrev => {
                let offset = if action == WMAction::FocusNext { 1 } else { -1 };
                if let Some(target) = self.get_neighbor(offset) {
                    if self.get_current_window().as_ref() != Some(&target) {
                        self.move_cursor_to_window(target, effects);
                    }
                }
            }
            WMAction::SwapNext | WMAction::SwapPrev => {
                let offset = if action == WMAction::SwapNext { 1 } else { -1 };
                if let (Some(cur), Some(target)) =
                    (self.get_current_window(), self.get_neighbor(offset))
                {
                    if cur != target {
                        self.swap_windows(cur.clone(), target, effects);
                        self.move_cursor_to_window(cur, effects);
                    }
                }
            }
            WMAction::AdjustMasterRatio(delta) => {
                self.config.master_ratio = (self.config.master_ratio + delta).clamp(0.1, 0.9);
                if self.visible_windows.len() > 1 {
                    self.recompute_layout(effects);
                }
            }
            WMAction::ToggleStash => self.toggle_stash(effects),
            WMAction::RestoreAll => self.restore_all_stashed(effects),
            WMAction::CloseAll => self.close_all_stashed(effects),
            WMAction::Spawn(command) => self.spawn_command(command, effects),
            WMAction::ReloadConfig => {
                self.config = load_config();
                self.recompute_layout(effects);
            }
            WMAction::Quit => todo!(),
        }
    }

    // Helpers
    pub fn close_window(&mut self, window: WindowElement, effects: &mut Vec<BackendEffect>) {
        self.visible_windows.retain(|w| w != &window);
        effects.push(BackendEffect::CloseWindow(window));
        self.recompute_layout(effects);
        self.normal_state_under_cursor(effects);
    }
    pub fn minimize_window(&mut self, window: WindowElement, effects: &mut Vec<BackendEffect>) {
        if let Some(from) = self.get_window_geometry(&window) {
            let to = self.bottom_exit_rect();
            self.anim.start_exiting(window.clone(), from, to);
        }
        self.visible_windows.retain(|w| w != &window);
        self.stashed_windows.push(window.clone());
        let stash_layout = calculate_stash_layout(self.screen_size, self.stashed_windows.len());
        let mut size = stash_layout.previews.last().unwrap().preview_rect.size;
        size.w *= 2;
        size.h *= 2;
        effects.push(BackendEffect::SetWindowSize {
            window: window.clone(),
            size,
        });
        effects.push(BackendEffect::UnmapWindow(window));
        self.recompute_layout(effects);
        self.normal_state_under_cursor(effects);
    }
    pub fn maximize_window(&mut self, window: WindowElement, effects: &mut Vec<BackendEffect>) {
        for other in self.visible_windows.iter().filter(|w| **w != window) {
            if let Some(from) = self.get_window_geometry(&other) {
                let to = self.bottom_exit_rect();
                self.anim.start_exiting(other.clone(), from, to);
            }
        }
        let others: Vec<_> = self
            .visible_windows
            .drain(..)
            .filter(|w| w != &window)
            .collect();
        for other in others {
            self.stashed_windows.push(other.clone());
            let stash_layout = calculate_stash_layout(self.screen_size, self.stashed_windows.len());
            let mut size = stash_layout.previews.last().unwrap().preview_rect.size;
            size.w *= 2;
            size.h *= 2;
            effects.push(BackendEffect::SetWindowSize {
                window: other.clone(),
                size,
            });
            effects.push(BackendEffect::UnmapWindow(other.clone()));
        }
        self.visible_windows = vec![window.clone()];
        self.recompute_layout(effects);
        effects.push(BackendEffect::SetFocus(Some(window)));
    }
    pub fn swap_windows(
        &mut self,
        w1: WindowElement,
        w2: WindowElement,
        effects: &mut Vec<BackendEffect>,
    ) {
        let i1 = self.visible_windows.iter().position(|w| w == &w1);
        let i2 = self.visible_windows.iter().position(|w| w == &w2);
        if let (Some(i1), Some(i2)) = (i1, i2) {
            self.visible_windows.swap(i1, i2);
            self.anim
                .sync_layout(&self.visible_windows, &self.visible_rects);
            effects.push(BackendEffect::MapWindow {
                window: self.visible_windows[i1].clone(),
                loc: self.visible_rects[i1].loc,
            });
            effects.push(BackendEffect::SetWindowSize {
                window: self.visible_windows[i1].clone(),
                size: self.visible_rects[i1].size,
            });
            effects.push(BackendEffect::MapWindow {
                window: self.visible_windows[i2].clone(),
                loc: self.visible_rects[i2].loc,
            });
            effects.push(BackendEffect::SetWindowSize {
                window: self.visible_windows[i2].clone(),
                size: self.visible_rects[i2].size,
            });
        }
    }
    pub fn restore_stashed(&mut self, window: WindowElement, effects: &mut Vec<BackendEffect>) {
        let stash_layout = calculate_stash_layout(self.screen_size, self.stashed_windows.len());
        if let Some(idx) = self.stashed_windows.iter().position(|w| w == &window) {
            if let Some(preview) = stash_layout.previews.get(idx) {
                self.anim.set_origin(window.clone(), preview.preview_rect);
            }
        }
        self.stashed_windows.retain(|w| w != &window);
        self.visible_windows.push(window.clone());
        self.recompute_layout(effects);
        effects.push(BackendEffect::SetFocus(Some(window)));
        if self.stashed_windows.is_empty() {
            self.toggle_stash(effects);
        } else {
            self.update_stash_under_cursor();
        }
    }
    pub fn close_stashed(&mut self, window: WindowElement, effects: &mut Vec<BackendEffect>) {
        self.stashed_windows.retain(|w| w != &window);
        effects.push(BackendEffect::CloseWindow(window));
        if self.stashed_windows.is_empty() {
            self.toggle_stash(effects);
        } else {
            self.update_stash_under_cursor();
        }
    }
    pub fn restore_all_stashed(&mut self, effects: &mut Vec<BackendEffect>) {
        let stash_layout = calculate_stash_layout(self.screen_size, self.stashed_windows.len());
        for (idx, window) in self.stashed_windows.iter().enumerate() {
            if let Some(preview) = stash_layout.previews.get(idx) {
                self.anim.set_origin(window.clone(), preview.preview_rect);
            }
        }
        let all = std::mem::take(&mut self.stashed_windows);
        self.visible_windows.extend(all);
        self.recompute_layout(effects);
        self.toggle_stash(effects);
    }
    pub fn close_all_stashed(&mut self, effects: &mut Vec<BackendEffect>) {
        let all = std::mem::take(&mut self.stashed_windows);
        for w in all {
            effects.push(BackendEffect::CloseWindow(w));
        }
        self.toggle_stash(effects);
    }
    pub fn toggle_stash(&mut self, effects: &mut Vec<BackendEffect>) {
        if let WMState::StashOpened { .. } = self.state {
            self.anim.close_stash();
            self.normal_state_under_cursor(effects);
        } else {
            self.anim.open_stash();
            self.state = WMState::StashOpened {
                mouse_area: StashArea::Outside,
            };
            effects.push(BackendEffect::SetFocus(None));
        }
    }
    pub fn select_window(&mut self, window: WindowElement, effects: &mut Vec<BackendEffect>) {
        self.state = WMState::WindowSelected {
            window,
            hovered_window: None,
            hovered_button: None,
        };
        effects.push(BackendEffect::SetFocus(None));
    }
    pub fn spawn_command(&mut self, command: String, effects: &mut Vec<BackendEffect>) {
        effects.push(BackendEffect::Spawn(command));
    }

    pub fn window_at(&self, pos: Point<i32, Logical>) -> Option<WindowElement> {
        let idx = self
            .visible_rects
            .iter()
            .position(|rect| rect.contains(pos))?;
        self.visible_windows.get(idx).cloned()
    }
    pub fn normal_state_under_cursor(&mut self, effects: &mut Vec<BackendEffect>) {
        let under = self.window_at(self.last_pointer_pos);
        self.rebound.reset();
        if let WMState::StashOpened { .. } = self.state {
            self.anim.close_stash();
        }
        self.state = WMState::Normal {
            active_window: under.clone(),
        };
        effects.push(BackendEffect::SetFocus(under));
    }
    pub fn move_cursor_to_window(
        &mut self,
        window: WindowElement,
        effects: &mut Vec<BackendEffect>,
    ) {
        if let Some(rect) = self.get_window_geometry(&window) {
            let center = Point::new(rect.loc.x + rect.size.w / 2, rect.loc.y + rect.size.h / 2);
            self.last_pointer_pos = center;
            self.rebound.reset();
            effects.push(BackendEffect::SetPointerLocation(center));
        }
    }

    pub fn stash_area_at(&self, pos: Point<i32, Logical>) -> StashArea {
        let layout = calculate_stash_layout(self.screen_size, self.stashed_windows.len());
        if layout.restore_all.contains(pos) {
            StashArea::RestoreAll
        } else if layout.close_all.contains(pos) {
            StashArea::CloseAll
        } else {
            let mut found = None;
            for (win, preview) in self.stashed_windows.iter().zip(layout.previews.iter()) {
                if preview.close_button.contains(pos) {
                    found = Some(StashArea::PreviewClose(win.clone()));
                    break;
                } else if preview.main_rect.contains(pos) {
                    found = Some(StashArea::Preview(win.clone()));
                    break;
                }
            }
            if let Some(f) = found {
                f
            } else if layout.main_rect.contains(pos) {
                StashArea::Background
            } else {
                StashArea::Outside
            }
        }
    }
    pub fn update_stash_under_cursor(&mut self) {
        if matches!(self.state, WMState::StashOpened { .. }) {
            let area = self.stash_area_at(self.last_pointer_pos);
            self.state = WMState::StashOpened { mouse_area: area };
        }
    }

    fn get_current_window(&self) -> Option<WindowElement> {
        match &self.state {
            WMState::Normal { active_window } => active_window.clone(),
            WMState::WindowSelected { window, .. } => Some(window.clone()),
            WMState::StashOpened { .. } => None,
        }
    }

    fn get_neighbor(&self, offset: isize) -> Option<WindowElement> {
        let len = self.visible_windows.len();
        if len == 0 {
            return None;
        }
        let idx = self
            .get_current_window()
            .and_then(|cur| self.visible_windows.iter().position(|w| w == &cur))
            .map(|i| (i as isize + offset).rem_euclid(len as isize) as usize)
            .unwrap_or(0);
        self.visible_windows.get(idx).cloned()
    }

    fn recompute_layout(&mut self, effects: &mut Vec<BackendEffect>) {
        self.visible_rects =
            master_slave_layout(self.screen_size, self.visible_windows.len(), &self.config);
        self.anim
            .sync_layout(&self.visible_windows, &self.visible_rects);
        for (win, rect) in self.visible_windows.iter().zip(self.visible_rects.iter()) {
            effects.push(BackendEffect::MapWindow {
                window: win.clone(),
                loc: rect.loc,
            });
            effects.push(BackendEffect::SetWindowSize {
                window: win.clone(),
                size: rect.size,
            });
        }
    }

    fn get_window_for_edge(&self, edge: Edge, y: i32) -> Option<WindowElement> {
        if self.visible_windows.is_empty() {
            return None;
        }
        if edge == Edge::Left || self.visible_windows.len() == 1 {
            return self.visible_windows.first().cloned();
        }
        for (i, rect) in self.visible_rects.iter().enumerate().skip(1) {
            if y >= rect.loc.y && y <= rect.loc.y + rect.size.h {
                return self.visible_windows.get(i).cloned();
            }
        }
        self.visible_windows.last().cloned()
    }

    fn get_window_geometry(&self, window: &WindowElement) -> Option<Rectangle<i32, Logical>> {
        let idx = self.visible_windows.iter().position(|w| w == window)?;
        self.visible_rects.get(idx).copied()
    }

    fn bottom_exit_rect(&self) -> Rectangle<i32, Logical> {
        Rectangle::new(
            Point::new(self.screen_size.w / 2, self.screen_size.h),
            Size::new(1, 1),
        )
    }
}
