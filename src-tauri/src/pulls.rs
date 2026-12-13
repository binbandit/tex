//! Fixed read-only GitHub operations. The CLI owns authentication and receives no project paths.
use crate::agents::find_cli;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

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
    let mut child = Command::new(executable)
        .current_dir("/")
        .args(["api", "--hostname", "github.com"])
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_DEBUG")
        .env_remove("GH_REPO")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context("Could not start GitHub CLI")?;
    const MAX: u64 = 12 * 1024 * 1024;
    let mut output = Vec::new();
    let receive = async {
        let stdout = child.stdout.take().context("Missing GitHub response")?;
        stdout.take(MAX + 1).read_to_end(&mut output).await?;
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
        author { login } headRefName baseRefName reviewDecision mergeable
        commits(last:1) { nodes { commit { oid statusCheckRollup { state } } } }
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
        row["oid"] = commit["oid"].clone();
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
      reviewThreads(last:50){totalCount nodes {isResolved path line comments(last:10){totalCount nodes{author{login} bodyText createdAt}}}}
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

pub async fn files(request: Files) -> Result<Vec<Value>> {
    let Files { pull, page } = request;
    pull.validate()?;
    ensure!((1..=100).contains(&page), "Invalid file page");
    let path = format!(
        "repos/{}/pulls/{}/files?per_page=30&page={page}",
        pull.repo, pull.number
    );
    let response = read(&github()?, &[&path]).await?;
    let files = response.as_array().context("No file list returned")?;
    Ok(files.iter().map(|file| json!({
        "path":file["filename"],"previous":file["previous_filename"],"status":file["status"],
        "added":file["additions"],"removed":file["deletions"],"patch":file["patch"]
    })).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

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
