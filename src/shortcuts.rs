#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserShortcut {
    LockBrowser,
    NewTab,
    NewWindow,
    CloseTab,
    ReopenClosedTab,
    NewPrivateTab,
    FocusOmnibox,
    FindInPage,
    OpenHistory,
    OpenDownloads,
    ToggleBookmark,
    OpenBookmarks,
    ToggleBookmarksBar,
    OpenCommandPalette,
    ToggleSplitView,
    ToggleSidebar,
    ToggleAutoHideTopBar,
    ToggleReaderMode,
    CaptureScreenshot,
    ToggleSidePanel,
    OpenMediaControls,
    CopyCleanUrl,
    ToggleMiniplayer,
    PrevWorkspace,
    NextWorkspace,
    SwitchTabIndex(usize),
    CycleTab(isize),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Print,
    Reload,
    HardReload,
    ToggleMuteActiveTab,
    BookmarkAllTabs,
    OpenDevTools,
    ToggleFullscreen,
    GoBack,
    GoForward,
    GoHome,
    ClearBrowsingDataShortcut,
    ViewSource,
    FindNext,
    FindPrev,
    Escape,
}

pub fn match_shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<BrowserShortcut> {
    match (ctrl, shift, alt, vk) {
        (true, true, false, 0x4C) => Some(BrowserShortcut::LockBrowser),
        (true, false, false, 0x54) => Some(BrowserShortcut::NewTab),
        (true, false, false, 0x4E) => Some(BrowserShortcut::NewWindow),
        (true, false, false, 0x57) => Some(BrowserShortcut::CloseTab),
        (true, true, false, 0x54) => Some(BrowserShortcut::ReopenClosedTab),
        (true, true, false, 0x4E) => Some(BrowserShortcut::NewPrivateTab),
        (true, false, false, 0x4C) | (false, false, true, 0x44) | (false, false, false, 0x75) => {
            Some(BrowserShortcut::FocusOmnibox)
        }
        (true, false, false, 0x46) => Some(BrowserShortcut::FindInPage),
        (true, false, false, 0x48) => Some(BrowserShortcut::OpenHistory),
        (true, false, false, 0x4A) => Some(BrowserShortcut::OpenDownloads),
        (true, false, false, 0x44) => Some(BrowserShortcut::ToggleBookmark),
        (true, true, false, 0x44) => Some(BrowserShortcut::BookmarkAllTabs),
        (true, true, false, 0x4F) => Some(BrowserShortcut::OpenBookmarks),
        (true, true, false, 0x42) => Some(BrowserShortcut::ToggleBookmarksBar),
        (true, false, false, 0x4B) | (true, true, false, 0x50) => {
            Some(BrowserShortcut::OpenCommandPalette)
        }
        (true, true, false, 0x53) => Some(BrowserShortcut::ToggleSplitView),
        (true, false, true, 0x53) => Some(BrowserShortcut::ToggleSidebar),
        (true, false, true, 0x54) => Some(BrowserShortcut::ToggleAutoHideTopBar),
        (true, false, true, 0x52) => Some(BrowserShortcut::ToggleReaderMode),
        (true, true, false, 0x58) => Some(BrowserShortcut::CaptureScreenshot),
        (true, false, true, 0x50) => Some(BrowserShortcut::ToggleSidePanel),
        (true, false, false, 0x4D) => Some(BrowserShortcut::ToggleMuteActiveTab),
        (true, true, false, 0x4D) => Some(BrowserShortcut::OpenMediaControls),
        (true, true, false, 0x43) => Some(BrowserShortcut::CopyCleanUrl),
        (false, false, true, 0x50) => Some(BrowserShortcut::ToggleMiniplayer),
        (true, false, true, 0x25) => Some(BrowserShortcut::PrevWorkspace),
        (true, false, true, 0x27) => Some(BrowserShortcut::NextWorkspace),
        (true, false, false, 0x31..=0x39) => {
            Some(BrowserShortcut::SwitchTabIndex((vk - 0x31) as usize))
        }
        (true, false, false, 0x09) | (true, false, false, 0x22) => {
            Some(BrowserShortcut::CycleTab(1))
        }
        (true, true, false, 0x09) | (true, false, false, 0x21) => {
            Some(BrowserShortcut::CycleTab(-1))
        }
        (true, _, false, 0xBB | 0x6B) => Some(BrowserShortcut::ZoomIn),
        (true, _, false, 0xBD | 0x6D) => Some(BrowserShortcut::ZoomOut),
        (true, false, false, 0x30 | 0x60) => Some(BrowserShortcut::ZoomReset),
        (true, false, false, 0x50) => Some(BrowserShortcut::Print),
        (true, true, false, 0x52) | (true, false, false, 0x74) => {
            Some(BrowserShortcut::HardReload)
        }
        (true, false, false, 0x52) | (false, false, false, 0x74) => Some(BrowserShortcut::Reload),
        (true, true, false, 0x49) | (false, false, false, 0x7B) => {
            Some(BrowserShortcut::OpenDevTools)
        }
        (false, false, false, 0x7A) => Some(BrowserShortcut::ToggleFullscreen),
        (false, false, true, 0x25) => Some(BrowserShortcut::GoBack),
        (false, false, true, 0x27) => Some(BrowserShortcut::GoForward),
        (false, false, true, 0x24) => Some(BrowserShortcut::GoHome),
        (true, true, false, 0x2E) => Some(BrowserShortcut::ClearBrowsingDataShortcut),
        (true, false, false, 0x55) => Some(BrowserShortcut::ViewSource),
        (false, false, false, 0x72) => Some(BrowserShortcut::FindNext),
        (false, true, false, 0x72) => Some(BrowserShortcut::FindPrev),
        (false, false, false, 0x1B) => Some(BrowserShortcut::Escape),
        _ => None,
    }
}

pub fn is_browser_shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
    match_shortcut(vk, ctrl, shift, alt).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_standard_qol_shortcuts() {
        assert_eq!(match_shortcut(0x4C, true, false, false), Some(BrowserShortcut::FocusOmnibox));
        assert_eq!(match_shortcut(0x44, false, false, true), Some(BrowserShortcut::FocusOmnibox));
        assert_eq!(match_shortcut(0x75, false, false, false), Some(BrowserShortcut::FocusOmnibox));
        assert_eq!(match_shortcut(0x52, true, true, false), Some(BrowserShortcut::HardReload));
        assert_eq!(match_shortcut(0x74, true, false, false), Some(BrowserShortcut::HardReload));
        assert_eq!(match_shortcut(0x4D, true, false, false), Some(BrowserShortcut::ToggleMuteActiveTab));
        assert_eq!(match_shortcut(0x44, true, true, false), Some(BrowserShortcut::BookmarkAllTabs));
        assert_eq!(match_shortcut(0x21, true, false, false), Some(BrowserShortcut::CycleTab(-1)));
        assert_eq!(match_shortcut(0x22, true, false, false), Some(BrowserShortcut::CycleTab(1)));
        assert_eq!(match_shortcut(0x24, false, false, true), Some(BrowserShortcut::GoHome));
        assert_eq!(match_shortcut(0x2E, true, true, false), Some(BrowserShortcut::ClearBrowsingDataShortcut));
        assert_eq!(match_shortcut(0x55, true, false, false), Some(BrowserShortcut::ViewSource));
        assert_eq!(match_shortcut(0x72, false, false, false), Some(BrowserShortcut::FindNext));
        assert_eq!(match_shortcut(0x72, false, true, false), Some(BrowserShortcut::FindPrev));
        assert_eq!(match_shortcut(0x1B, false, false, false), Some(BrowserShortcut::Escape));
    }
}
