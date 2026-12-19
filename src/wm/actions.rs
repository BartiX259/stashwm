#[derive(Debug, Clone, PartialEq)]
pub enum WMAction {
    // Acts on the current window
    Close,
    Minimize,
    Maximize,
    // Layout commands
    SwapMaster,
    FocusMaster,
    FocusNext,
    FocusPrev,
    SwapNext,
    SwapPrev,
    AdjustMasterRatio(f32),
    // Stash commands
    ToggleStash,
    RestoreAll,
    CloseAll,
    // General
    Spawn(String),
    ReloadConfig,
    Quit,
}
