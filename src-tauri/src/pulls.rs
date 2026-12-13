//! Fixed GitHub operations. The CLI owns authentication and receives no project paths.
use crate::agents::find_cli;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::timeout,
};

#[derive(Deserialize)]
pub struct List {
    repo: String,
    cursor: String,
}

#[derive(Deserialize)]
pub struct Pull {
    repo: String,
    number: u32,
}

#[derive(Deserialize)]
pub struct Files {
    #[serde(flatten)]
    pull: Pull,
    page: u32,
    head: String,
}

#[derive(Deserialize)]
pub struct Review {
    #[serde(flatten)]
    pull: Pull,
    head: String,
    decision: ReviewDecision,
    body: String,
    comments: Vec<ReviewComment>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum ReviewDecision {
    Comment,
    Approve,
    RequestChanges,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
enum Side {
    Left,
    Right,
}

#[derive(Deserialize, Serialize)]
struct ReviewComment {
    path: String,
    line: u32,
    side: Side,
    body: String,
}

fn repository(value: &str) -> Option<(&str, &str)> {
    let (owner, name) = value.split_once('/')?;
    let valid = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && !matches!(s, "." | "..")
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    };
    (valid(owner) && valid(name)).then_some((owner, name))
}

fn github_remote(remote: &str) -> Option<String> {
    let remote = remote.trim().trim_end_matches('/');
    let path = [
        "git@github.com:",
        "ssh://git@github.com/",
        "https://github.com/",
    ]
    .iter()
    .find_map(|prefix| remote.strip_prefix(prefix))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    repository(path).map(|_| path.to_owned())
}

pub async fn origin(root: &Path) -> Option<String> {
    if !root.is_absolute() || root.parent().is_none() {
        return None;
    }
    let output = timeout(
        Duration::from_secs(3),
        Command::new("/usr/bin/git")
            .current_dir(root)
            .args([
                "config",
                "--local",
                "--no-includes",
                "--get",
                "remote.origin.url",
            ])
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    github_remote(std::str::from_utf8(&output.stdout).ok()?)
}

fn github() -> Result<PathBuf> {
    find_cli("gh").context("Install GitHub CLI and run gh auth login for github.com.")
}

async fn read(executable: &Path, args: &[&str]) -> Result<Value> {
    api(executable, args, None).await
}

async fn api(executable: &Path, args: &[&str], input: Option<&[u8]>) -> Result<Value> {
    let mut child = Command::new(executable)
        .current_dir("/")
        .args(["api", "--hostname", "github.com"])
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_DEBUG")
        .env_remove("GH_FORCE_TTY")
        .env_remove("GH_REPO")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context("Could not start GitHub CLI")?;
    const MAX: u64 = 12 * 1024 * 1024;
    let mut output = Vec::new();
    let receive = async {
        let mut stdout = child
            .stdout
            .take()
            .context("Missing GitHub response")?
            .take(MAX + 1);
        let send = async {
            if let Some(input) = input {
                let mut stdin = child.stdin.take().context("Missing GitHub CLI input")?;
                stdin.write_all(input).await?;
            }
            Ok::<_, anyhow::Error>(())
        };
        tokio::try_join!(send, async {
            stdout.read_to_end(&mut output).await?;
            Ok(())
        })?;
        ensure!(
            output.len() as u64 <= MAX,
            "Response too large. View this pull request on GitHub."
        );
        if !child.wait().await?.success() {
            bail!(
                "GitHub request failed. Check the repository, network and gh auth status for github.com."
            );
        }
        Ok::<_, anyhow::Error>(())
    };
    timeout(Duration::from_secs(30), receive)
        .await
        .context("GitHub request timed out")??;
    serde_json::from_slice(&output).context("Unexpected response from GitHub CLI")
}

async fn query(repo: &str, query: &str, variables: &[&str]) -> Result<Value> {
    let (owner, name) = repository(repo).context("Enter a GitHub owner/repository")?;
    let doc = format!("query={query}");
    let user = format!("owner={owner}");
    let project = format!("name={name}");
    let mut args = vec!["graphql", "-f", &doc, "-f", &user, "-f", &project];
    args.extend_from_slice(variables);
    let mut response = read(&github()?, &args).await?;
    ensure!(
        response["errors"].is_null(),
        "GitHub could not load the requested data."
    );
    let repo = response
        .pointer_mut("/data/repository")
        .context("Missing GitHub response")?
        .take();
    ensure!(
        repo.is_object(),
        "Repository unavailable to your GitHub account"
    );
    Ok(repo)
}

const INDEX: &str = r#"query($owner:String!, $name:String!, $after:String) {
  repository(owner:$owner, name:$name) {
    pullRequests(first:40, after:$after, orderBy:{field:UPDATED_AT,direction:DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number title state isDraft isInMergeQueue viewerDidAuthor updatedAt additions deletions
        author { login } headRefName baseRefName oid: headRefOid reviewDecision mergeable
        commits(last:1) { nodes { commit { statusCheckRollup { state } } } }
      }
    }
  }
}"#;

pub async fn list(request: List) -> Result<Value> {
    let mut vars = vec![];
    let cursor = format!("after={}", request.cursor);
    if !request.cursor.is_empty() {
        ensure!(
            request.cursor.len() < 2048
                && request
                    .cursor
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/=_-".contains(&b)),
            "Invalid page"
        );
        vars.extend(["-f", &*cursor]);
    }
    let mut page = query(&request.repo, INDEX, &vars).await?["pullRequests"].take();
    for row in page["nodes"]
        .as_array_mut()
        .context("No pull request list returned")?
    {
        let commit = row["commits"]["nodes"][0]["commit"].clone();
        row["checks"] = commit["statusCheckRollup"]["state"].clone();
        row.as_object_mut()
            .context("Invalid pull request")?
            .remove("commits");
    }
    Ok(page)
}

const DETAIL: &str = r#"query($owner:String!, $name:String!, $number:Int!) {
  repository(owner:$owner, name:$name) {
    pullRequest(number:$number){
      number bodyText changedFiles headRefOid
      comments(last:50){totalCount nodes {author{login} bodyText createdAt}}
      reviews(last:50){totalCount nodes {author{login} bodyText state createdAt}}
      reviewThreads(last:50){totalCount nodes {
        isResolved isOutdated path line diffSide
        comments(last:10){totalCount nodes{author{login} bodyText createdAt url}}
      }}
      commits(last:100){totalCount nodes {commit {oid messageHeadline committedDate author{name}}}}
      head: commits(last:1){nodes{commit{statusCheckRollup{contexts(first:100){
        totalCount nodes {
          ... on CheckRun {name status conclusion}
          ... on StatusContext {context state}
        }
      }}}}}
    }
  }
}"#;

impl Pull {
    fn validate(&self) -> Result<()> {
        ensure!(
            repository(&self.repo).is_some() && (1..=i32::MAX as u32).contains(&self.number),
            "Invalid GitHub pull request"
        );
        Ok(())
    }

    fn route(&self) -> String {
        format!("repos/{}/pulls/{}", self.repo, self.number)
    }

    async fn verify_head(&self, executable: &Path, head: &str, review: bool) -> Result<()> {
        let current = read(executable, &["--method", "GET", &self.route()]).await?;
        ensure!(
            current["number"] == self.number
                && current["base"]["repo"]["full_name"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case(&self.repo)),
            "GitHub returned a different pull request destination."
        );
        ensure!(
            current["head"]["sha"].as_str() == Some(head),
            "The pull request head changed. Refresh to review the latest revision."
        );
        ensure!(
            !review || current["state"] == "open",
            "The pull request is closed."
        );
        Ok(())
    }

    pub async fn detail(&self) -> Result<Value> {
        self.validate()?;
        let mut item = query(
            &self.repo,
            DETAIL,
            &["-F", &format!("number={}", self.number)],
        )
        .await?["pullRequest"]
            .take();
        ensure!(item["number"] == self.number, "Pull request unavailable");
        item["checks"] =
            item["head"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"].clone();
        item.as_object_mut()
            .context("Invalid pull request")?
            .remove("head");
        Ok(item)
    }
    pub async fn open(&self) -> Result<()> {
        self.validate()?;
        let url = format!("https://github.com/{}/pull/{}", self.repo, self.number);
        ensure!(
            Command::new("/usr/bin/open")
                .arg(url)
                .status()
                .await?
                .success(),
            "Could not open GitHub"
        );
        Ok(())
    }
}

fn validate_head(head: &str) -> Result<()> {
    ensure!(
        head.len() == 40
            && head
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "A full GitHub head SHA is required."
    );
    Ok(())
}

impl Review {
    fn payload(&self) -> Result<Vec<u8>> {
        self.pull.validate()?;
        validate_head(&self.head)?;
        let body = self.body.trim();
        ensure!(body.len() <= 65_536, "Review summary is too long.");
        ensure!(
            self.comments.len() <= 50,
            "A review can include up to 50 inline comments."
        );
        for comment in &self.comments {
            ensure!(
                !comment.path.is_empty()
                    && comment.path.len() <= 4096
                    && !comment.path.contains('\0')
                    && (1..=i32::MAX as u32).contains(&comment.line)
                    && !comment.body.trim().is_empty()
                    && comment.body.len() <= 65_536,
                "Invalid inline review comment."
            );
        }
        if matches!(self.decision, ReviewDecision::RequestChanges) {
            ensure!(!body.is_empty(), "Enter a summary to request changes.");
        }
        if matches!(self.decision, ReviewDecision::Comment) {
            ensure!(
                !body.is_empty() || !self.comments.is_empty(),
                "Enter a review comment."
            );
        }
        let mut payload = json!({
            "commit_id": self.head,
            "event": self.decision,
            "comments": self.comments,
        });
        if !body.is_empty() {
            payload["body"] = json!(body);
        }
        Ok(serde_json::to_vec(&payload)?)
    }

    pub async fn submit(&self) -> Result<()> {
        self.submit_with(&github()?).await
    }

    async fn submit_with(&self, executable: &Path) -> Result<()> {
        let payload = self.payload()?;
        let path = format!("{}/reviews", self.pull.route());
        self.pull.verify_head(executable, &self.head, true).await?;
        api(executable, &["--method", "POST", &path, "--input", "-"], Some(&payload))
            .await
            .context("GitHub CLI could not confirm the review was sent. Check the pull request on GitHub before retrying.")?;
        Ok(())
    }
}

pub async fn files(request: Files) -> Result<Vec<Value>> {
    let Files { pull, page, head } = request;
    pull.validate()?;
    validate_head(&head)?;
    ensure!((1..=100).contains(&page), "Invalid file page");
    let path = format!("{}/files?per_page=30&page={page}", pull.route());
    let executable = github()?;
    pull.verify_head(&executable, &head, false).await?;
    let response = read(&executable, &["--method", "GET", &path]).await?;
    pull.verify_head(&executable, &head, false).await?;
    let files = response.as_array().context("No file list returned")?;
    Ok(files.iter().map(|file| json!({
        "path":file["filename"],"previous":file["previous_filename"],"status":file["status"],
        "added":file["additions"],"removed":file["deletions"],"patch":file["patch"]
    })).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    fn fake_github(dir: &Path) -> Result<PathBuf> {
        let executable = dir.join("gh");
        fs::write(
            &executable,
            r#"#!/bin/sh
set -eu
dir=${0%/*}
printf '%s\n' "$*" >> "$dir/args"
case "$*" in
  'api --hostname github.com --method GET repos/team/ledger/pulls/12')
    cat "$dir/head"
    ;;
  'api --hostname github.com --method POST repos/team/ledger/pulls/12/reviews --input -')
    cat > "$dir/payload"
    if [ -f "$dir/fail-post" ]; then exit 1; fi
    printf '{"id":42}\n'
    ;;
  *) exit 1 ;;
esac
"#,
        )?;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
        Ok(executable)
    }

    const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";

    fn review() -> Review {
        serde_json::from_value(json!({
            "repo": "team/ledger",
            "number": 12,
            "head": HEAD,
            "decision": "REQUEST_CHANGES",
            "body": "Please cover `cache` and $(literal)\non review.",
            "comments": [
                {"path":"src/ledger.rs","side":"LEFT","line":22,"body":"Keep this check."},
                {"path":"src/ledger.rs","side":"RIGHT","line":28,"body":"Add the guard."},
            ],
        }))
        .expect("valid review fixture")
    }

    fn github_pull(repo: &str, number: u32, sha: &str, state: &str) -> Value {
        json!({"number": number, "base": {"repo": {"full_name": repo}}, "head": {"sha": sha}, "state": state})
    }

    #[tokio::test]
    async fn submits_one_review_with_pinned_head_and_inline_locations_over_stdin() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let cli = fake_github(dir)?;
        let review = review();
        fs::write(
            dir.join("head"),
            github_pull("Team/Ledger", 12, HEAD, "open").to_string(),
        )?;
        review.submit_with(&cli).await?;
        let args = fs::read_to_string(dir.join("args"))?;
        assert_eq!(
            args.lines().collect::<Vec<_>>(),
            [
                "api --hostname github.com --method GET repos/team/ledger/pulls/12",
                "api --hostname github.com --method POST repos/team/ledger/pulls/12/reviews --input -"
            ]
        );
        let sent: Value = serde_json::from_slice(&fs::read(dir.join("payload"))?)?;
        assert_eq!(sent["commit_id"], HEAD);
        assert_eq!(sent["event"], "REQUEST_CHANGES");
        assert_eq!(sent["body"], review.body);
        assert_eq!(sent["comments"], json!(review.comments));

        fs::write(dir.join("fail-post"), "")?;
        assert!(review.submit_with(&cli).await.is_err());
        assert_eq!(fs::read_to_string(dir.join("args"))?.lines().count(), 4);
        Ok(())
    }

    #[tokio::test]
    async fn refuses_to_post_when_github_cannot_confirm_the_displayed_destination_and_head()
    -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let cli = fake_github(dir)?;
        let review = review();
        for response in [
            github_pull("team/ledger", 12, &"a".repeat(40), "open"),
            github_pull("other/ledger", 12, HEAD, "open"),
            github_pull("team/ledger", 13, HEAD, "open"),
            github_pull("team/ledger", 12, HEAD, "closed"),
            json!({"number": 12}),
        ] {
            fs::write(dir.join("head"), response.to_string())?;
            assert!(review.submit_with(&cli).await.is_err());
        }
        assert!(
            fs::read_to_string(dir.join("args"))?
                .lines()
                .all(|line| line.contains("--method GET"))
        );
        assert!(!dir.join("payload").exists());
        Ok(())
    }

    #[test]
    fn validates_summary_requirements_and_inline_anchors() {
        let mut review = review();
        review.body.clear();
        assert!(review.payload().is_err());
        review.decision = ReviewDecision::Comment;
        assert!(review.payload().is_ok());
        review.comments[0].line = 0;
        assert!(review.payload().is_err());
        review.comments.clear();
        assert!(review.payload().is_err());
        review.decision = ReviewDecision::Approve;
        assert!(review.payload().is_ok());
        review.head.truncate(7);
        assert!(review.payload().is_err());
    }

    #[tokio::test]
    async fn suggests_only_the_github_slug_from_a_local_origin() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let git = dir.path().join(".git");
        std::fs::create_dir_all(git.join("refs"))?;
        std::fs::create_dir_all(git.join("objects"))?;
        std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n")?;
        std::fs::write(
            git.join("config"),
            "[remote \"origin\"]\n url = git@github.com:team/ledger-api.git\n",
        )?;
        assert_eq!(origin(dir.path()).await.as_deref(), Some("team/ledger-api"));
        assert_eq!(
            github_remote("https://github.com/team/ledger-api.git/").as_deref(),
            Some("team/ledger-api")
        );
        for url in [
            "https://other.invalid/team/ledger",
            "https://user@github.com/team/ledger",
            "git@github.com:team/ledger?key=example",
        ] {
            assert_eq!(github_remote(url), None);
        }
        Ok(())
    }

    #[test]
    fn rejects_invalid_pull_targets_before_launching_a_process() {
        for (repo, number) in [
            ("owner/name", 0),
            ("../name", 1),
            ("owner/name/extra", 1),
            ("owner/name?x=1", 1),
            ("file:///tmp", 1),
        ] {
            assert!(
                Pull {
                    repo: repo.into(),
                    number
                }
                .validate()
                .is_err()
            );
        }
    }
}
