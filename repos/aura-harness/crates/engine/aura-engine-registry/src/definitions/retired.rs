use super::COORDINATOR_DEFINITION;

/// Built-in definitions as earlier versions wrote them: name and blake3
/// hash of the file. A file still byte for byte like one was never edited,
/// so loading writes the current built-in over it.
pub(super) const RETIRED_SEEDS: &[(&str, &str)] = &[
    (
        COORDINATOR_DEFINITION,
        "3fb423f1d35fa1f511aa3b2773038a1cce6a05a00c911918dc27579ca360b819",
    ),
    (
        COORDINATOR_DEFINITION,
        "6576782db9578ef2edeb45ccdba0983f9a9a74f1999112f010e5fa14d85216e3",
    ),
    (
        COORDINATOR_DEFINITION,
        "a861b09a8d8705ef2a184ee24f6f16b9ba4880a8302f7d4f61d34fc50c4eae31",
    ),
    (
        COORDINATOR_DEFINITION,
        "71a0b1bf1bd11c0d72143a0b38b72db8bad7dd0b4096087bc5e0576dc2c820ce",
    ),
    (
        COORDINATOR_DEFINITION,
        "4b23567e372b7d57fa6f138a5e1e17c892f0b0ca6cc40d8031941a8db7b3224c",
    ),
];
