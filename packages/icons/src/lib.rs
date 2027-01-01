#![forbid(unsafe_code)]

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString, Styled as _, Svg, px, svg};

const PICTURE: &str = "pirap/pirap.png";

macro_rules! icons {
    ($($name:ident => $file:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon {
            $($name),+
        }

        impl Icon {
            const ALL: &[Self] = &[$(Self::$name),+];

            fn path(self) -> &'static str {
                match self {
                    $(Self::$name => concat!("pirap/icons/", $file, ".svg")),+
                }
            }

            fn drawing(self) -> &'static [u8] {
                match self {
                    $(Self::$name => include_bytes!(concat!("../assets/icons/", $file, ".svg"))),+
                }
            }
        }
    };
}

icons! {
    Arrow => "arrow",
    Bold => "bold",
    Branch => "branch",
    Bullets => "bullets",
    Chart => "chart",
    Check => "check",
    Checklist => "checklist",
    Chevron => "chevron",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    Close => "close",
    Code => "code",
    CodeBlock => "code-block",
    Collection => "collection",
    Commit => "commit",
    Cookie => "cookie",
    Copy => "copy",
    Document => "document",
    Download => "download",
    Eye => "eye",
    EyeOff => "eye-off",
    Flow => "flow",
    Folder => "folder",
    GitHub => "github",
    Globe => "globe",
    Heading => "heading",
    History => "history",
    InlineCode => "inline-code",
    Italic => "italic",
    Link => "link",
    List => "list",
    Lock => "lock",
    Moon => "moon",
    More => "more",
    Numbers => "numbers",
    Panel => "panel",
    Pencil => "pencil",
    Picture => "picture",
    Plug => "plug",
    Plus => "plus",
    Quote => "quote",
    Search => "search",
    Send => "send",
    Settings => "settings",
    Shield => "shield",
    Sidebar => "sidebar",
    Sliders => "sliders",
    Spinner => "spinner",
    Stage => "stage",
    Stop => "stop",
    Sun => "sun",
    Table => "table",
    Tag => "tag",
    Terminal => "terminal",
    Trash => "trash",
    Tree => "tree",
    Unstage => "unstage",
    Minus => "minus",
    Warning => "warning",
}

impl Icon {
    pub fn sized(self, pixels: f32) -> Svg {
        svg().path(self.path()).size(px(pixels)).flex_none()
    }
}

pub fn app_picture() -> &'static str {
    PICTURE
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == PICTURE {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/pirap.png"))));
        }
        match Icon::ALL.iter().find(|icon| icon.path() == path) {
            Some(icon) => Ok(Some(Cow::Borrowed(icon.drawing()))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(
            Icon::ALL
                .iter()
                .map(|icon| icon.path())
                .filter(|own| own.starts_with(path))
                .map(SharedString::new_static),
        );
        Ok(paths)
    }
}
