use gpui_kit::SharedString;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loss {
    DiskFull,
    NotWritten,
    NoName { environment: SharedString },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaving {
    pub workspace: Option<SharedString>,
    pub loses: Loss,
}
