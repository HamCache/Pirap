use pirap_application::ports::{FoundFile, Inspection};
use pirap_domain::{BranchKey, ImportKind};
use pirap_text::Msg;

use crate::dev::states::{named, root};
use crate::screens::choose::model::{Chooser, Recent, Trouble, TroubleReason};

fn recents() -> Vec<Recent> {
    let home = std::env::home_dir().unwrap_or_default();
    [
        ("work/axum-shop", named("feat/checkout"), Msg::CommonToday),
        ("work/payment-api", named("main"), Msg::CommonYesterday),
        (
            "Documents/sandbox",
            BranchKey::NoGit,
            Msg::CommonDaysAgo {
                count: "3".to_owned(),
            },
        ),
    ]
    .into_iter()
    .map(|(path, branch, opened)| Recent {
        root: root(&home.join(path).display().to_string()),
        branch: Some(branch),
        opened,
    })
    .collect()
}

pub fn chooser_state(state: &str) -> Option<Chooser> {
    let recent = recents();
    let shop = recent[0].root.clone();
    let model = match state {
        "recent" => Chooser {
            recent,
            ..Chooser::default()
        },
        "first" => Chooser::default(),
        "found" => Chooser {
            chosen: Some(Inspection {
                is_pirap_workspace: false,
                branch: named("feat/checkout"),
                found: vec![
                    FoundFile::OpenApi(shop.as_path().join("openapi.json")),
                    FoundFile::Variables {
                        kind: ImportKind::Dotenv,
                        path: shop.as_path().join(".env"),
                    },
                ],
                root: shop,
            }),
            recent,
            ..Chooser::default()
        },
        "error" => Chooser {
            trouble: Some(Trouble {
                path: recent[1].root.as_path().to_owned(),
                reason: TroubleReason::NotFound,
            }),
            recent,
            ..Chooser::default()
        },
        _ => return None,
    };
    Some(model)
}
