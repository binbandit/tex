use std::{fs, os::unix::fs::symlink, time::Duration};

use serde_json::json;
use tempfile::tempdir;
use tex_tools::{Access, access, definitions, execute, revert};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

#[test]
fn advertised_tools_have_known_access_and_closed_argument_schemas() {
    let mut names = Vec::new();
    for tool in definitions() {
        let function = &tool["function"];
        let name = function["name"].as_str().unwrap();
        assert_eq!(function["parameters"]["additionalProperties"], false);
        names.push((name.to_owned(), access(name).unwrap()));
    }
    names.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        names,
        [
            ("edit_file", Access::Write),
            ("list_files", Access::Read),
            ("read_file", Access::Read),
            ("search", Access::Read),
            ("shell", Access::Shell),
            ("write_file", Access::Write),
        ]
        .map(|(name, access)| (name.to_owned(), access))
    );
    assert!(access("web").is_err());
}

#[tokio::test]
async fn read_tools_stay_in_the_workspace_and_skip_restricted_paths() {
    let root = tempdir().unwrap();
    let dir = root.path();
    let outside = tempdir().unwrap();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/main"), "first\nmatch here\nlast").unwrap();
    fs::write(dir.join(".env"), "match hidden").unwrap();
    fs::write(outside.path().join("other"), "match outside").unwrap();
    symlink(outside.path(), dir.join("link")).unwrap();
    fs::hard_link(outside.path().join("other"), dir.join("other")).unwrap();
    let token = CancellationToken::new();

    for (tool, args, expected) in [
        ("list_files", json!({}), "src/\nsrc/main\n"),
        (
            "search",
            json!({"query":"match"}),
            "src/main:2:match here\n",
        ),
        (
            "read_file",
            json!({"path":"src/main","start_line":2,"end_line":2}),
            "match here\n",
        ),
    ] {
        let result = execute(dir, tool, args, token.clone()).await.unwrap();
        assert_eq!(result.output, expected);
        assert!(result.change.is_none());
    }
    for path in [".env", "../other", "link/other", "other"] {
        assert!(
            execute(dir, "read_file", json!({"path":path}), token.clone())
                .await
                .is_err()
        );
    }
    assert!(
        execute(
            dir,
            "write_file",
            json!({"path":"link/created","content":"x"}),
            token
        )
        .await
        .is_err()
    );
    assert!(!outside.path().join("created").exists());
}

#[tokio::test]
async fn writes_and_edits_require_matching_content_and_revert_only_unchanged_files() {
    let root = tempdir().unwrap();
    let dir = root.path();
    let path = dir.join("src/note");
    let create = json!({"path":"src/note","content":"one two one"});
    let token = CancellationToken::new();
    let created = execute(dir, "write_file", create.clone(), token.clone())
        .await
        .unwrap()
        .change
        .unwrap();
    assert!(
        execute(dir, "write_file", create, token.clone())
            .await
            .is_err()
    );
    let edit = |old| json!({"path":"src/note","old_text":old,"new_text":"three"});
    assert!(
        execute(dir, "edit_file", edit("one"), token.clone())
            .await
            .is_err()
    );
    let result = execute(dir, "edit_file", edit("two"), token).await.unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "one three one");
    assert!(!result.output.contains("one"));
    assert!(revert(dir, &created).is_err());
    revert(dir, &result.change.unwrap()).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "one two one");
    revert(dir, &created).unwrap();
    assert!(!path.exists());
}

#[tokio::test]
async fn shell_cancellation_interrupts_a_running_command() {
    let root = tempdir().unwrap();
    let token = CancellationToken::new();
    let args = json!({"command":"touch started; sleep 30 & wait"});
    let shell = execute(root.path(), "shell", args, token.clone());
    let stop = async {
        while !root.path().join("started").exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        token.cancel();
    };
    let (result, ()) = timeout(Duration::from_secs(5), async { tokio::join!(shell, stop) })
        .await
        .unwrap();
    assert!(result.unwrap_err().to_string().contains("cancelled"));
}
