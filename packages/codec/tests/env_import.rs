use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use pirap_application::ports::EnvironmentFiles;
use pirap_codec::EnvironmentCodec;
use pirap_domain::env_file::MAX_IMPORT_BYTES;
use pirap_domain::env_file::{
    BrokenReason, Change, ImportError, ImportedFile, ImportedGroup, WarningReason, import_rows,
    source_changes,
};
use pirap_domain::{Environment, ImportKind, ImportSource, SecretMap, Variable};

use WarningReason::{
    AssignmentInsideBlockSkipped, CommandKeptAsText, CommandSkipped, FolderUnknown, NameSkipped,
    NestedValueSkipped, NoValueInFile, NullReadAsEmpty, OtherDocumentSkipped, OtherFileNotRead,
    ReferenceKeptAsText, RepeatedName,
};

fn read(kind: ImportKind, path: &str, text: &str) -> Result<ImportedFile, ImportError> {
    EnvironmentCodec.import(&kind, Path::new(path), text)
}

fn dotenv(text: &str) -> ImportedFile {
    read(ImportKind::Dotenv, ".env", text).expect("a readable .env")
}

fn envrc(text: &str) -> ImportedFile {
    read(ImportKind::Envrc, ".envrc", text).expect("a readable .envrc")
}

fn cargo(text: &str) -> Result<ImportedFile, ImportError> {
    read(ImportKind::Cargo, "/work/shop/.cargo/config.toml", text)
}

fn compose(text: &str) -> Result<ImportedFile, ImportError> {
    read(ImportKind::Compose, "compose.yaml", text)
}

fn json(text: &str) -> Result<ImportedFile, ImportError> {
    read(ImportKind::Json, "env.json", text)
}

fn yaml(text: &str) -> Result<ImportedFile, ImportError> {
    read(ImportKind::Yaml, "env.yaml", text)
}

fn in_group(group: &ImportedGroup) -> Vec<(&str, &str, usize)> {
    group
        .variables
        .iter()
        .map(|v| (v.name.as_str(), v.value.expose(), v.line))
        .collect()
}

fn values(file: &ImportedFile) -> Vec<(&str, &str, usize)> {
    assert_eq!(file.groups.len(), 1);
    assert_eq!(file.groups[0].title, None);
    in_group(&file.groups[0])
}

fn warnings(file: &ImportedFile) -> Vec<(usize, &str, WarningReason)> {
    file.warnings
        .iter()
        .map(|warning| {
            let name = warning.name.as_ref().map_or("", |name| name.as_str());
            (warning.line, name, warning.reason.clone())
        })
        .collect()
}

fn broken(line: usize, column: usize, reason: BrokenReason) -> Result<ImportedFile, ImportError> {
    Err(ImportError::Broken {
        line,
        column,
        reason,
    })
}

#[test]
fn a_dotenv_file_gives_its_values_with_their_lines() {
    let file = dotenv(
        "# shop\n\
         PORT=3000\n\
         \n\
         export HOST = localhost   # the host\n\
         COLOR=#ff0000\n\
         ANCHOR=page#top\n\
         EMPTY=\n\
         EMPTY_WITH_NOTE= # nothing\n\
         SINGLE='a \\n $B # c'\n\
         DOUBLE=\"a\\tb\\n\\\"c\\\" \\\\ \\q\" # note\n\
         BACKTICK=`it's \"both\"`\n\
         LINES=\"one\n\
         two=2\n\
         # three\"\n\
         AFTER=it's fine\n\
         export=1\n\
         ชื่อ.a-b=ค่า\n\
         URL=postgres://me:pw@host/db?a=b",
    );
    assert_eq!(
        values(&file),
        [
            ("PORT", "3000", 2),
            ("HOST", "localhost", 4),
            ("COLOR", "#ff0000", 5),
            ("ANCHOR", "page#top", 6),
            ("EMPTY", "", 7),
            ("EMPTY_WITH_NOTE", "", 8),
            ("SINGLE", "a \\n $B # c", 9),
            ("DOUBLE", "a\tb\n\"c\" \\ \\q", 10),
            ("BACKTICK", "it's \"both\"", 11),
            ("LINES", "one\ntwo=2\n# three", 12),
            ("AFTER", "it's fine", 15),
            ("export", "1", 16),
            ("ชื่อ.a-b", "ค่า", 17),
            ("URL", "postgres://me:pw@host/db?a=b", 18),
        ]
    );
    assert_eq!(warnings(&file), []);
}

#[test]
fn a_dotenv_file_from_windows_reads_the_same() {
    let file = dotenv("\u{feff}A=1\r\nB=\"x\r\ny\"\r\nC='z'\r\n");
    assert_eq!(
        values(&file),
        [("A", "1", 1), ("B", "x\ny", 2), ("C", "z", 4)]
    );
}

#[test]
fn what_dotenv_tools_would_expand_is_kept_and_reported() {
    let file = dotenv(
        "A=${HOST}:$PORT\n\
         B=\"${HOST:-localhost}\"\n\
         C=\"cost \\$PRICE\"\n\
         D='${HOST}'\n\
         E=$5\n\
         F=$(whoami)\n\
         G=\"\\\\$HOST\"\n",
    );
    assert_eq!(
        values(&file),
        [
            ("A", "${HOST}:$PORT", 1),
            ("B", "${HOST:-localhost}", 2),
            ("C", "cost $PRICE", 3),
            ("D", "${HOST}", 4),
            ("E", "$5", 5),
            ("F", "$(whoami)", 6),
            ("G", "\\$HOST", 7),
        ]
    );
    assert_eq!(
        warnings(&file),
        [
            (1, "A", ReferenceKeptAsText),
            (2, "B", ReferenceKeptAsText),
            (6, "F", CommandKeptAsText),
            (7, "G", ReferenceKeptAsText),
        ]
    );
}

#[test]
fn the_last_value_of_a_repeated_name_wins_and_is_reported() {
    let long_name = "N".repeat(300);
    let file = dotenv(&format!("A=1\nB=2\nA=3\nHOME\n{long_name}=1\n"));
    assert_eq!(values(&file), [("A", "3", 3), ("B", "2", 2)]);
    let too_long = pirap_domain::NameError::TooLong { limit: 255 };
    assert_eq!(
        warnings(&file),
        [
            (3, "A", RepeatedName { first_line: 1 }),
            (4, "HOME", NoValueInFile),
            (5, "", NameSkipped(too_long)),
        ]
    );
}

#[test]
fn a_broken_dotenv_file_says_where() {
    for (text, line, column, reason) in [
        (
            "A=1\n\n\n\n\nPORT=3000\nAPP_NAME=\"axum shop\n",
            7,
            10,
            BrokenReason::UnclosedQuote,
        ),
        ("A='x\nB='y'\n", 1, 3, BrokenReason::UnclosedQuote),
        ("A=\"x\\", 1, 3, BrokenReason::UnclosedQuote),
        ("ก=\"ข\" ค", 1, 7, BrokenReason::TextAfterQuote),
        (
            "A=1\n  not an assignment\n",
            2,
            3,
            BrokenReason::NotAnAssignment,
        ),
        ("two words=1", 1, 1, BrokenReason::NotAnAssignment),
        ("=1", 1, 1, BrokenReason::NotAnAssignment),
        ("$(touch x)", 1, 1, BrokenReason::NotAnAssignment),
    ] {
        assert_eq!(
            read(ImportKind::Dotenv, ".env", text),
            broken(line, column, reason),
            "{text:?}"
        );
    }
}

#[test]
fn an_envrc_gives_only_its_plain_assignments() {
    let file = envrc(
        "use flake\n\
         export A=1 B='two words' # note\n\
         C=foo\"bar $HOST\"'baz'\\ end; D=2\n\
         export E=~/shop\n\
         LATER=1; export LATER\n\
         export UNKNOWN\n\
         export F=$(cat token)\n\
         G=\"`date`\"\n\
         H=1 make run\n\
         [ -f .x ] && export I=1\n\
         J=(1 2)\n\
         K+=more\n\
         L=\"a\\nb\\$c \\\" d\"\n\
         M=1 \\\n  N=2\n\
         O=a > out.txt\n\
         P=${X:-$(id)}\n\
         Q=${X:-\"a } b\"'}'}\n\
         R=$'a\\'b'\n\
         S=\"${X:-it's}\"\n\
         T=1 && U=2\n\
         V=()\n\
         export W=last",
    );
    assert_eq!(
        values(&file),
        [
            ("A", "1", 2),
            ("B", "two words", 2),
            ("C", "foobar $HOSTbaz end", 3),
            ("D", "2", 3),
            ("E", "~/shop", 4),
            ("LATER", "1", 5),
            ("L", "a\\nb$c \" d", 13),
            ("M", "1", 14),
            ("N", "2", 15),
            ("Q", "${X:-\"a } b\"'}'}", 18),
            ("S", "${X:-it's}", 20),
            ("W", "last", 23),
        ]
    );
    assert_eq!(
        warnings(&file),
        [
            (1, "", CommandSkipped),
            (3, "C", ReferenceKeptAsText),
            (4, "E", ReferenceKeptAsText),
            (6, "UNKNOWN", NoValueInFile),
            (7, "F", CommandSkipped),
            (8, "G", CommandSkipped),
            (9, "", CommandSkipped),
            (10, "", CommandSkipped),
            (11, "", CommandSkipped),
            (12, "", CommandSkipped),
            (16, "", CommandSkipped),
            (17, "P", CommandSkipped),
            (18, "Q", ReferenceKeptAsText),
            (19, "R", CommandSkipped),
            (20, "S", ReferenceKeptAsText),
            (21, "", CommandSkipped),
            (22, "", CommandSkipped),
        ]
    );
}

#[test]
fn an_assignment_that_may_not_happen_is_not_taken_from_an_envrc() {
    let file = envrc(
        "if [ -n \"$CI\" ]; then\n  export A=1\nelse export B=2; fi\n\
         f() {\n  C=3\n}\n\
         for x in 1 2; do D=4; done\n\
         case $X in\n  a) E=5 ;;\nesac\n\
         (\n  F=6\n)\n\
         false ||\n  G=7\n\
         cat <<-'END'\n  H=8\nI=9\n\tEND\n\
         echo \"\nJ=10\n\"\n\
         K=11 # if\n\
         L='if'\n",
    );
    assert_eq!(values(&file), [("K", "11", 23), ("L", "if", 24)]);
    let inside: Vec<(usize, &str)> = file
        .warnings
        .iter()
        .filter(|warning| warning.reason == AssignmentInsideBlockSkipped)
        .map(|warning| {
            let name = warning.name.as_ref().unwrap();
            (warning.line, name.as_str())
        })
        .collect();
    assert_eq!(inside, [(2, "A"), (3, "B"), (5, "C"), (7, "D"), (12, "F")]);
}

#[test]
fn a_command_in_the_background_of_an_envrc_ends_there() {
    let file = envrc("sleep 1 &\nA=1\nB=2 & C=3\nmake &> log\nD=4\nmake 2>&1\nE=5\ntrue |&\nF=6\n");
    assert_eq!(
        values(&file),
        [("A", "1", 2), ("C", "3", 3), ("D", "4", 5), ("E", "5", 7)]
    );
    let lines: Vec<usize> = file.warnings.iter().map(|warning| warning.line).collect();
    assert_eq!(lines, [1, 3, 4, 6, 8]);
}

#[test]
fn a_shift_in_an_envrc_does_not_start_a_here_document() {
    let file = envrc(
        "((x = 1 << 4))\nA=1\nfor ((i=1; i<<2; i++)); do B=2; done\nC=3\n((x = (1 + 2) << 1))\nD=4\n\
         (cat <<X\nE=5\nX\n)\ncat <<X\nG=7\nX\nF=6\n",
    );
    assert_eq!(
        values(&file),
        [("A", "1", 2), ("C", "3", 4), ("D", "4", 6), ("F", "6", 14)]
    );
}

#[test]
fn a_command_in_an_envrc_never_runs() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("envrc_never_runs");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let names = ["plain", "substitution", "backtick", "redirect", "default"];
    let at = |name: &str| folder.join(name).to_str().unwrap().to_owned();
    let text = format!(
        "touch '{}'\nexport A=$(touch '{}')\nB=`touch '{}'`\nC=1 > '{}'\nD=${{NONE:-$(touch '{}')}}\nPORT=3000\n",
        at("plain"),
        at("substitution"),
        at("backtick"),
        at("redirect"),
        at("default"),
    );
    let files_made = || {
        names
            .iter()
            .filter(|name| folder.join(name).exists())
            .count()
    };

    for kind in [ImportKind::Envrc, ImportKind::Dotenv] {
        let _ = read(kind, ".envrc", &text);
    }
    assert_eq!(values(&envrc(&text)), [("PORT", "3000", 6)]);
    assert_eq!(files_made(), 0);

    let status = Command::new("/bin/sh")
        .args(["-c", &text])
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(files_made(), names.len(), "the file does run in a shell");
}

#[test]
fn a_broken_envrc_says_where() {
    for (text, line, column, reason) in [
        ("A=1\nB=\"x\n", 2, 3, BrokenReason::UnclosedQuote),
        ("B='x", 1, 3, BrokenReason::UnclosedQuote),
        ("B=$(ls", 1, 3, BrokenReason::UnclosedCommand),
        ("B=\"${X\"", 1, 4, BrokenReason::UnclosedCommand),
        ("B=`ls", 1, 3, BrokenReason::UnclosedCommand),
    ] {
        assert_eq!(
            read(ImportKind::Envrc, ".envrc", text),
            broken(line, column, reason),
            "{text:?}"
        );
    }
}

#[test]
fn cargo_env_reads_every_form_and_resolves_relative_paths() {
    let file = cargo(
        "[build]\njobs = 4\n\n\
         [env]\n\
         Z_FIRST = \"z\"\n\
         FORCED = { value = \"f\", force = true }\n\
         ASSETS = { value = \"assets/img\", relative = true }\n\
         NOT_RELATIVE = { value = \"assets\", relative = false }\n\
         ABSOLUTE = { value = \"/opt/x\", relative = true }\n\
         LINES = '''\none\ntwo'''\n\
         [env.TABLE]\n\
         value = \"data\"\n\
         relative = true\n",
    )
    .unwrap();
    assert_eq!(
        values(&file),
        [
            ("Z_FIRST", "z", 5),
            ("FORCED", "f", 6),
            ("ASSETS", "/work/shop/assets/img", 7),
            ("NOT_RELATIVE", "assets", 8),
            ("ABSOLUTE", "/opt/x", 9),
            ("LINES", "one\ntwo", 10),
            ("TABLE", "/work/shop/data", 13),
        ]
    );
    assert_eq!(warnings(&file), []);

    let without_a_folder = read(
        ImportKind::Cargo,
        "config.toml",
        "[env]\nA = { value = \"x\", relative = true }",
    )
    .unwrap();
    assert_eq!(values(&without_a_folder), [("A", "x", 2)]);
    assert_eq!(warnings(&without_a_folder), [(2, "A", FolderUnknown)]);

    assert_eq!(values(&cargo("[build]\njobs = 4\n").unwrap()), []);
}

#[test]
fn a_broken_cargo_file_says_where() {
    use BrokenReason::{NotNamesAndValues, Syntax, WrongType};
    for (text, line, column, reason) in [
        ("[env]\nA = \"x", 2, 7, Syntax),
        ("[env]\nA = 1\n", 2, 5, WrongType),
        ("[env]\nA = { force = true }\n", 2, 5, WrongType),
        (
            "[env]\nA = { value = \"x\", force = 1 }\n",
            2,
            28,
            WrongType,
        ),
        ("env = 1\n", 1, 7, NotNamesAndValues),
    ] {
        assert_eq!(cargo(text), broken(line, column, reason), "{text:?}");
    }
}

#[test]
fn compose_gives_one_group_for_each_service() {
    let file = compose(
        "x-common: &common\n  LOG: info\n  PORT: 1\n\
         services:\n\
         \x20 web:\n\
         \x20   image: shop\n\
         \x20   env_file: .env\n\
         \x20   environment:\n\
         \x20     <<: *common\n\
         \x20     PORT: 3000\n\
         \x20     VERSION: 1.10\n\
         \x20     DEBUG: no\n\
         \x20     URL: postgres://me:${PW:-hunter2}@db/shop\n\
         \x20     PRICE: $$5 and $$HOME\n\
         \x20     FROM_SHELL:\n\
         \x20     QUOTED: \"\"\n\
         \x20 worker:\n\
         \x20   environment:\n\
         \x20     - A=1=2\n\
         \x20     - 'B=two words'\n\
         \x20     - FROM_SHELL\n\
         \x20     - A=3\n\
         \x20 db:\n\
         \x20   image: postgres\n\
         \x20 empty:\n",
    )
    .unwrap();
    let titles: Vec<_> = file.groups.iter().map(|g| g.title.as_deref()).collect();
    assert_eq!(titles, [Some("web"), Some("worker")]);
    assert_eq!(
        in_group(&file.groups[0]),
        [
            ("PORT", "3000", 10),
            ("VERSION", "1.10", 11),
            ("DEBUG", "no", 12),
            ("URL", "postgres://me:${PW:-hunter2}@db/shop", 13),
            ("PRICE", "$5 and $HOME", 14),
            ("QUOTED", "", 16),
            ("LOG", "info", 2),
        ]
    );
    assert_eq!(
        in_group(&file.groups[1]),
        [("A", "3", 22), ("B", "two words", 20)]
    );
    assert_eq!(
        warnings(&file),
        [
            (7, "", OtherFileNotRead),
            (13, "URL", ReferenceKeptAsText),
            (15, "FROM_SHELL", NoValueInFile),
            (21, "FROM_SHELL", NoValueInFile),
            (22, "A", RepeatedName { first_line: 19 }),
        ]
    );
}

#[test]
fn a_nearer_map_wins_over_every_map_it_merges() {
    let file = compose(
        "a: &a {X: a, Y: a}\nb: &b {<<: *a, Y: b, Z: b}\nc: &c {Z: c, W: c}\n\
         services: {web: {environment: {<<: [*b, *c], W: own}}}\n",
    )
    .unwrap();
    let mut found = in_group(&file.groups[0]);
    found.sort_unstable();
    assert_eq!(
        found,
        [("W", "own", 4), ("X", "a", 1), ("Y", "b", 2), ("Z", "b", 2)]
    );
    assert_eq!(warnings(&file), []);
}

#[test]
fn a_broken_compose_file_says_where() {
    use BrokenReason::{NoServices, NotNamesAndValues, Syntax, UnclosedQuote, WrongType};
    for (text, line, column, reason) in [
        ("", 1, 1, NoServices),
        ("name: shop\n", 1, 1, NoServices),
        ("services: 1\n", 1, 11, NotNamesAndValues),
        ("services:\n  a:\n    environment: x\n", 3, 18, WrongType),
        (
            "services:\n  a:\n    environment: [[x]]\n",
            3,
            19,
            WrongType,
        ),
        (
            "services:\n  a:\n    environment: {X: [1]}\n",
            3,
            22,
            WrongType,
        ),
        ("services:\n  a: *nothing\n", 2, 6, Syntax),
        ("services: \"x\n", 1, 11, UnclosedQuote),
    ] {
        assert_eq!(compose(text), broken(line, column, reason), "{text:?}");
    }
}

#[test]
fn flat_json_keeps_every_value_as_it_is_written() {
    let file = json(
        "\u{feff}{\n  \"PORT\": 3000,\n  \"VERSION\": 1.10, \"BIG\": 12345678901234567890123,\n\
         \x20 \"ON\": true,\n  \"NONE\": null,\n  \"TEXT\": \"a\\n\\u0e01 \\ud83d\\ude00\",\n\
         \x20 \"LIST\": [1, {\"a\": \"]\"}],\n  \"PORT\": \"4000\",\n  \"a{b\": 1\n}\n",
    )
    .unwrap();
    assert_eq!(
        values(&file),
        [
            ("PORT", "4000", 8),
            ("VERSION", "1.10", 3),
            ("BIG", "12345678901234567890123", 3),
            ("ON", "true", 4),
            ("NONE", "", 5),
            ("TEXT", "a\nก \u{1f600}", 6),
        ]
    );
    assert_eq!(
        warnings(&file),
        [
            (5, "NONE", NullReadAsEmpty),
            (7, "LIST", NestedValueSkipped),
            (8, "PORT", RepeatedName { first_line: 2 }),
            (9, "", NameSkipped(pirap_domain::NameError::Character('{'))),
        ]
    );
}

#[test]
fn a_broken_json_file_says_where() {
    use BrokenReason::{NotNamesAndValues, Syntax, UnexpectedEnd};
    for (text, line, reason) in [
        ("", 1, UnexpectedEnd),
        ("{\"A\": 1,\n\"B\": ", 2, UnexpectedEnd),
        ("{\"A\": 1,\n B: 2}", 2, Syntax),
        ("{\"A\": 1}\n\nx", 3, Syntax),
        ("{\n\"A\": \"\\ud800\"}", 2, Syntax),
        ("[1]", 1, NotNamesAndValues),
        ("\"text\"", 1, NotNamesAndValues),
    ] {
        match json(text) {
            Err(ImportError::Broken {
                line: found_line,
                reason: found,
                ..
            }) => assert_eq!((found_line, found), (line, reason), "{text:?}"),
            other => panic!("{text:?} gave {other:?}"),
        }
    }
    assert_eq!(json("{\"ก\": x}"), broken(1, 7, Syntax));
}

#[test]
fn flat_yaml_keeps_every_value_as_it_is_written() {
    let file = yaml(
        "# note\nPORT: 3000\nVERSION: 1.10\nMODE: 0755\nDEBUG: no\nNONE: ~\nTILDE: \"~\"\n\
         TEXT: |\n  one\n  two\nNESTED:\n  a: 1\nLIST: [1]\nPORT: 4000\nCOPY: &x y\nALIAS: *x\n---\nA: 1\n",
    )
    .unwrap();
    assert_eq!(
        values(&file),
        [
            ("PORT", "4000", 14),
            ("VERSION", "1.10", 3),
            ("MODE", "0755", 4),
            ("DEBUG", "no", 5),
            ("NONE", "", 6),
            ("TILDE", "~", 7),
            ("TEXT", "one\ntwo\n", 8),
            ("COPY", "y", 15),
            ("ALIAS", "y", 16),
        ]
    );
    assert_eq!(
        warnings(&file),
        [
            (17, "", OtherDocumentSkipped),
            (6, "NONE", NullReadAsEmpty),
            (11, "NESTED", NestedValueSkipped),
            (13, "LIST", NestedValueSkipped),
            (14, "PORT", RepeatedName { first_line: 2 }),
        ]
    );
    assert_eq!(values(&yaml("").unwrap()), []);
    assert_eq!(values(&yaml("# only a note\n").unwrap()), []);
}

#[test]
fn an_empty_first_document_gives_way_to_the_next() {
    for text in ["---\n---\nA: 1\n", "---\n# note\n---\n~\n---\nA: 1\n"] {
        let line = text.lines().count();
        let file = yaml(text).unwrap();
        assert_eq!(values(&file), [("A", "1", line)], "{text:?}");
        assert_eq!(warnings(&file), []);
    }
    let file = yaml("---\n---\nA: 1\n---\nB: 2\n").unwrap();
    assert_eq!(values(&file), [("A", "1", 3)]);
    assert_eq!(warnings(&file), [(4, "", OtherDocumentSkipped)]);
    let file = compose("---\n---\nservices: {web: {environment: {A: 1}}}\n").unwrap();
    assert_eq!(in_group(&file.groups[0]), [("A", "1", 3)]);
    assert_eq!(values(&yaml("---\n---\n").unwrap()), []);
}

#[test]
fn a_broken_yaml_file_says_where() {
    use BrokenReason::{NotNamesAndValues, Syntax, UnclosedQuote, UnexpectedEnd};
    for (text, line, reason) in [
        ("A: 1\nB: \"x\n", 2, UnclosedQuote),
        ("A:\n\tB: 2\n", 2, Syntax),
        ("A: {b: 1", 1, UnexpectedEnd),
        ("- a\n", 1, NotNamesAndValues),
        ("text", 1, NotNamesAndValues),
        ("A: 1\n? [a]\n: 1\n", 2, NotNamesAndValues),
    ] {
        match yaml(text) {
            Err(ImportError::Broken {
                line: found_line,
                reason: found,
                ..
            }) => assert_eq!((found_line, found), (line, reason), "{text:?}"),
            other => panic!("{text:?} gave {other:?}"),
        }
    }
}

#[test]
fn a_file_made_to_hang_the_app_gives_an_error() {
    let started = Instant::now();
    let mut bomb = "a0: &a0 [x, x]\n".to_owned();
    for level in 1..60 {
        let before = level - 1;
        bomb.push_str(&format!("a{level}: &a{level} [*a{before}, *a{before}]\n"));
    }
    let chain: String = (1..=100)
        .map(|level| format!("a{level}: &a{level} [*a{}]\n", level - 1))
        .collect();
    let chain = format!("a0: &a0 x\n{chain}");
    let deep_json = |depth: usize| format!("{{\"a\": {}{}}}", "[".repeat(depth), "]".repeat(depth));
    let deep_yaml = |depth: usize| format!("a: {}{}", "[".repeat(depth), "]".repeat(depth));
    let half_the_limit = MAX_IMPORT_BYTES / 2 - 10;
    for (result, reason) in [
        (yaml(&bomb), BrokenReason::TooManyAliases),
        (compose(&bomb), BrokenReason::TooManyAliases),
        (yaml(&chain), BrokenReason::TooDeep),
        (yaml(&deep_yaml(half_the_limit)), BrokenReason::TooDeep),
        (yaml(&"- ".repeat(half_the_limit)), BrokenReason::TooDeep),
        (json(&deep_json(65)), BrokenReason::TooDeep),
        (json(&deep_json(half_the_limit)), BrokenReason::TooDeep),
        (
            cargo(&format!("[env]\nA = {}", "[".repeat(half_the_limit))),
            BrokenReason::Syntax,
        ),
    ] {
        match result {
            Err(ImportError::Broken { reason: found, .. }) => assert_eq!(found, reason),
            other => panic!("{reason:?} gave {other:?}"),
        }
    }
    assert!(json(&deep_json(64)).is_ok());
    assert!(yaml(&deep_yaml(60)).is_ok());
    assert!(started.elapsed() < Duration::from_secs(30));
}

#[test]
fn a_file_at_the_limit_is_read_and_one_over_it_is_not() {
    let line = "A=\"x\"\n";
    let mut text = line.repeat(MAX_IMPORT_BYTES / line.len());
    text.push_str(&"#".repeat(MAX_IMPORT_BYTES - text.len()));
    let kinds = [
        ImportKind::Dotenv,
        ImportKind::Envrc,
        ImportKind::Cargo,
        ImportKind::Compose,
        ImportKind::Json,
        ImportKind::Yaml,
    ];
    assert!(read(ImportKind::Dotenv, ".env", &text).is_ok());
    text.push('#');
    for kind in kinds {
        assert_eq!(
            read(kind, "x", &text),
            Err(ImportError::TooLarge {
                limit: MAX_IMPORT_BYTES
            })
        );
    }
}

#[test]
fn eight_times_the_text_takes_about_eight_times_as_long() {
    const SHORT: usize = 5_000;
    const TOO_QUICK_TO_COMPARE: Duration = Duration::from_millis(100);
    const MOST_GROWTH: u32 = 30;

    let shells = [ImportKind::Dotenv, ImportKind::Envrc];
    let yamls = [ImportKind::Yaml, ImportKind::Compose];
    let starts: [(&[ImportKind], &[&str]); 4] = [
        (
            &shells,
            &["", "A=", "A=\"", "aaaa", "    ", "'' ", "((((", "A=${"],
        ),
        (&yamls, &["", "aaaa", "services:\n", "a: \"", "[[[["]),
        (&[ImportKind::Cargo], &["[env]\n", "[env]\nA = \"", "aaaa"]),
        (&[ImportKind::Json], &["{", "{\"a\": \"", "{\"a\": ["]),
    ];
    for piece in [
        "$(",
        "${",
        "A=$\"",
        "`",
        "\"",
        "'",
        "A=1 ",
        "if ",
        "(",
        "((",
        "<<A\n",
        "\\",
        "#",
        "${'",
        "=",
        "a=",
        "==a",
        "export ",
        "export A ",
        "A\n",
        "A=1\n",
        "A=1;",
        "&",
        "&\n",
        "a&",
        "|\n",
        ";;",
        "~",
        "$'",
        "$\"",
        "\\\n",
        " ",
        "\n",
        " #",
        "a: ",
        "a: 1\n",
        "- ",
        "- a\n",
        "{",
        "[",
        "{a: ",
        "\"a\":1,",
        "? ",
        ": ",
        "&a ",
        "*a ",
        "<<: ",
        "!a ",
        "|",
        "---\n",
        "[a]\n",
        "a.",
        "a.b=1\n",
        "\u{feff}",
        "ก",
    ] {
        for (kinds, starts) in starts {
            for (kind, start) in kinds
                .iter()
                .flat_map(|kind| starts.iter().map(move |s| (kind, *s)))
            {
                let is_repeated =
                    start.len() == 4 && start.bytes().all(|b| b == start.as_bytes()[0]);
                let run = |length: usize| {
                    let start = start.repeat(if is_repeated { length / 8 } else { 1 });
                    let text = format!("{start}+{}", piece.repeat(length / 2 / piece.len()));
                    let started = Instant::now();
                    let _ = read(kind.clone(), "/a/.cargo/config.toml", &text);
                    started.elapsed()
                };
                let quickest = |length: usize| (0..3).map(|_| run(length)).min();
                let grows_too_fast =
                    || quickest(8 * SHORT) > quickest(SHORT).map(|time| MOST_GROWTH * time);
                assert!(
                    run(8 * SHORT) < TOO_QUICK_TO_COMPARE || !(0..3).all(|_| grows_too_fast()),
                    "{kind:?} {start:?} {piece:?}"
                );
            }
        }
    }
}

#[test]
fn kinds_of_a_later_phase_are_refused() {
    for kind in [
        ImportKind::Postman,
        ImportKind::Insomnia,
        ImportKind::Bruno,
        ImportKind::Other("vault".to_owned()),
    ] {
        assert_eq!(
            read(kind.clone(), "x", "{}"),
            Err(ImportError::UnsupportedKind(kind))
        );
    }
}

#[test]
fn the_kind_comes_from_the_name_of_the_file() {
    for (path, kind) in [
        ("/shop/.env", Some(ImportKind::Dotenv)),
        ("/shop/.env.local", Some(ImportKind::Dotenv)),
        ("/shop/dev.env", Some(ImportKind::Dotenv)),
        ("/shop/.envrc", Some(ImportKind::Envrc)),
        ("/shop/.cargo/config.toml", Some(ImportKind::Cargo)),
        ("/shop/.cargo/config", Some(ImportKind::Cargo)),
        ("/shop/config.toml", None),
        ("/shop/docker-compose.dev.yml", Some(ImportKind::Compose)),
        ("/shop/compose.yaml", Some(ImportKind::Compose)),
        ("/shop/values.yaml", Some(ImportKind::Yaml)),
        ("/shop/.env.yaml", Some(ImportKind::Yaml)),
        ("/shop/.env.local.yml", Some(ImportKind::Yaml)),
        ("/shop/.env.json", Some(ImportKind::Json)),
        ("/shop/composer.yaml", Some(ImportKind::Yaml)),
        ("/shop/composed.yml", Some(ImportKind::Yaml)),
        ("/shop/compose.override.yaml", Some(ImportKind::Compose)),
        ("/shop/compose-dev.yaml", Some(ImportKind::Compose)),
        ("/shop/docker-compose_test.yml", Some(ImportKind::Compose)),
        ("/shop/values.JSON", Some(ImportKind::Json)),
        ("/shop/main.rs", None),
        ("/", None),
    ] {
        assert_eq!(EnvironmentCodec.kind_of(Path::new(path)), kind, "{path}");
    }
}

#[test]
fn the_import_screen_labels_the_secrets_and_not_the_port() {
    let file = dotenv(
        "PORT=3000\nJWT_SECRET=dev-only\nDATABASE_URL=postgres://shop:hunter2@localhost/shop\nRUST_LOG=shop=debug\n",
    );
    let name = |text: &str| text.parse().unwrap();
    let environment = Environment {
        variables: vec![
            Variable::plain(name("DATABASE_URL"), "postgres://localhost/shop"),
            Variable::plain(name("RUST_LOG"), "shop=debug"),
        ],
        ..Environment::default()
    };
    let incoming = &file.groups[0].variables;
    let rows = import_rows(incoming, &environment, &SecretMap::new(), |_, _| false);
    let shown: Vec<_> = rows
        .iter()
        .map(|row| {
            let value = row.variable.value.expose();
            let secret: Vec<&str> = row
                .secret_parts
                .iter()
                .map(|part| &value[part.range.clone()])
                .collect();
            (
                row.variable.name.as_str(),
                row.change,
                row.is_secret,
                secret,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("PORT", Change::Added, false, vec![]),
            ("JWT_SECRET", Change::Added, true, vec!["dev-only"]),
            ("DATABASE_URL", Change::Changed, true, vec!["hunter2"]),
            ("RUST_LOG", Change::Same, false, vec![]),
        ]
    );
    let source = ImportSource {
        kind: file.kind.clone(),
        path: ".env".to_owned(),
        group: None,
        extra: Default::default(),
    };
    let changes = source_changes(
        &source,
        incoming,
        &environment,
        &SecretMap::new(),
        |_, _| false,
    );
    assert_eq!(changes.rows, rows[..3]);
}

#[test]
fn nothing_an_import_prints_shows_a_value() {
    let file = dotenv("JWT_SECRET=hunter2\nA=\"${B:-hunter2}\"\n");
    assert!(!format!("{file:?}").contains("hunter2"));
    for error in [
        read(ImportKind::Dotenv, ".env", "A=\"hunter2").unwrap_err(),
        read(ImportKind::Envrc, ".envrc", "A='hunter2").unwrap_err(),
        cargo("[env]\nA = \"hunter2").unwrap_err(),
        cargo("[env]\nA = hunter2").unwrap_err(),
        compose("services: hunter2").unwrap_err(),
        json("\"hunter2\"").unwrap_err(),
        yaml("A: \"hunter2").unwrap_err(),
    ] {
        assert!(!format!("{error} {error:?}").contains("hunter2"));
    }
}
