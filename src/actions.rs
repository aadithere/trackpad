use serde::Serialize;

/// Every action the pad can run. One place for the whole catalogue.
pub struct ActionInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    /// Some((key, label, placeholder)) when the action needs a text parameter.
    pub param: Option<(&'static str, &'static str, &'static str)>,
}

pub const ACTIONS: &[ActionInfo] = &[
    ActionInfo { id: "volumeUp", label: "Volume up", icon: "VOL+", param: None },
    ActionInfo { id: "volumeDown", label: "Volume down", icon: "VOL-", param: None },
    ActionInfo { id: "toggleMute", label: "Mute / unmute", icon: "MUTE", param: None },
    ActionInfo { id: "brightnessUp", label: "Brightness up", icon: "BRI+", param: None },
    ActionInfo { id: "brightnessDown", label: "Brightness down", icon: "BRI-", param: None },
    ActionInfo { id: "mediaPlayPause", label: "Play / pause", icon: "PLAY", param: None },
    ActionInfo { id: "mediaNext", label: "Next track", icon: "NEXT", param: None },
    ActionInfo { id: "mediaPrevious", label: "Previous track", icon: "PREV", param: None },
    ActionInfo { id: "seekForward", label: "Seek forward 10 s", icon: "FWD", param: None },
    ActionInfo { id: "seekBackward", label: "Seek back 10 s", icon: "BACK", param: None },
    ActionInfo { id: "openUrl", label: "Open URL", icon: "URL", param: Some(("url", "URL", "https://example.com")) },
    ActionInfo { id: "openApp", label: "Open app", icon: "APP", param: Some(("exe", "Program or path", "notepad.exe")) },
];

/// Step sizes used when an action runs without a drag amount.
pub const VOLUME_STEP: f64 = 5.0;
pub const BRIGHTNESS_STEP: f64 = 8.0;
pub const SEEK_STEP_MS: f64 = 10_000.0;

pub fn find(id: &str) -> Option<&'static ActionInfo> {
    ACTIONS.iter().find(|a| a.id == id)
}

pub fn is_action(id: &str) -> bool {
    find(id).is_some()
}

pub fn label(id: &str) -> &str {
    find(id).map(|a| a.label).unwrap_or(id)
}

/// Actions that need a text parameter.
pub fn needs_param(id: &str) -> bool {
    find(id).map(|a| a.param.is_some()).unwrap_or(false)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionDto {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub needs_param: bool,
    pub param_key: Option<&'static str>,
    pub param_label: Option<&'static str>,
    pub param_placeholder: Option<&'static str>,
}

pub fn catalogue() -> Vec<ActionDto> {
    ACTIONS
        .iter()
        .map(|a| ActionDto {
            id: a.id,
            label: a.label,
            icon: a.icon,
            needs_param: a.param.is_some(),
            param_key: a.param.map(|p| p.0),
            param_label: a.param.map(|p| p.1),
            param_placeholder: a.param.map(|p| p.2),
        })
        .collect()
}
