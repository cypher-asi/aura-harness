//! Which panels are on screen: the ones the user shows or hides, and the
//! chat or side panel filling the room of the others.

use super::side_column::SideSlide;

/// Which panels are shown, and which fill the room of the others.
#[derive(Debug)]
pub(crate) struct PanelLayout {
    /// Whether the Record panel is visible
    pub(crate) record_visible: bool,
    /// Whether the Swarm panel is visible
    pub(crate) swarm_visible: bool,
    /// Whether the Sandbox panel is visible
    pub(crate) sandbox_visible: bool,
    /// Whether the chat panel fills the screen, the other panels hidden
    pub(crate) chat_expanded: bool,
    /// Whether the side panel fills the right column, over the Record
    /// panel, while it is shown
    pub(crate) side_expanded: bool,
    /// Whether the hamburger button has the right column open, in every
    /// section and app alike
    pub(crate) side_open: bool,
    /// The right column on its way open or closed
    pub(crate) side_slide: Option<SideSlide>,
    /// The lists the wheel scrolled off their highlight
    pub(crate) wheel: super::wheel_views::WheelViews,
    /// The list pitch, and the lists drawn at it this frame
    pub(crate) list_bands: super::list_bands::ListBands,
    /// The collapsibles drawn this frame
    pub(crate) fold_controls: super::fold_controls::FoldControls,
}

impl Default for PanelLayout {
    /// Every panel shown, none expanded.
    fn default() -> Self {
        Self {
            record_visible: true,
            swarm_visible: true,
            sandbox_visible: true,
            chat_expanded: false,
            side_expanded: false,
            side_open: true,
            side_slide: None,
            wheel: super::wheel_views::WheelViews::default(),
            list_bands: super::list_bands::ListBands::default(),
            fold_controls: super::fold_controls::FoldControls::default(),
        }
    }
}
