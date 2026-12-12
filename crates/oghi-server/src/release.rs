//! Release automation slice (v0.10 "pulse" shortlist): when a signed
//! `release.published` GitHub webhook arrives, the GitHub stack cache is
//! **warmed** (the merged eight-role payload renders once into the `ETag`
//! cache, so the CDN-cold stampede after the announcement revalidates
//! against warm data) and — when a GitHub token is configured — the
//! release page gets an **OG-preview comment** with the canonical image
//! URL and the README banner snippet.
//!
//! Slice scope (deliberate): a PAT (`OGHI_GITHUB_TOKEN`) drives the
//! comment; the full GitHub App installation-token flow stays parked for
//! v0.11+. The webhook never blocks on the comment — a failed post is a
//! response field, not a 5xx.

use async_trait::async_trait;

/// Posts the OG-preview comment on a published release. The seam exists so
/// tests (and self-hosters) can swap the transport.
#[async_trait]
pub trait ReleaseCommenter: Send + Sync {
    /// Posts `body` on release `release_id` of `repo` (`owner/name`).
    ///
    /// # Errors
    /// Transport failures and non-2xx upstream answers, as strings.
    async fn comment(&self, repo: &str, release_id: u64, body: &str) -> Result<(), String>;
}

/// The GitHub transport: `POST /repos/{repo}/releases/{id}/comments` with
/// a bearer token. A missing token is a configuration condition — the
/// caller decides whether to skip; this type still requires one to post.
pub struct GitHubReleaseCommenter {
    token: String,
    api_base: String,
}

impl GitHubReleaseCommenter {
    /// Builds the commenter over one PAT (fine-grained or classic — only
    /// `repo` scope on the target repository is needed).
    #[must_use]
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
            api_base: std::env::var("OGHI_GITHUB_API_BASE")
                .unwrap_or_else(|_| "https://api.github.com".to_owned()),
        }
    }

    /// Overrides the API root (tests).
    #[must_use]
    pub fn with_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.api_base = api_base.into();
        self
    }
}

#[async_trait]
impl ReleaseCommenter for GitHubReleaseCommenter {
    async fn comment(&self, repo: &str, release_id: u64, body: &str) -> Result<(), String> {
        let url = format!(
            "{}/repos/{}/releases/{release_id}/comments",
            self.api_base, repo
        );
        let response = reqwest::Client::new()
            .post(&url)
            .bearer_auth(&self.token)
            .header("User-Agent", "oghi-server")
            .header("Accept", "application/vnd.github+json")
            .json(&serde_json::json!({ "body": body }))
            .send()
            .await
            .map_err(|err| format!("release comment transport: {err}"))?;
        let status = response.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(format!("release comment status {status}"))
        }
    }
}

/// The comment body: the canonical OG preview image, a studio link, and
/// the README banner snippet. Plain markdown, deterministic — tests pin it.
#[must_use]
pub fn release_comment_body(public_url: &str, repo: &str, tag: &str) -> String {
    let image_url = format!("{public_url}/gh/{repo}.png?template=release-notes");
    let studio_url = format!("{public_url}/#/app/studio?source=gh%2F{repo}");
    let snippet = format!("```md\n[![ogh-preview]({image_url})]({studio_url})\n```");
    format!(
        "OG preview for `{tag}`\n\n\
         ![og preview]({image_url})\n\n\
         Rendered by oghi — remix this card at {studio_url}.\n\n\
         <details>\n<summary>README banner snippet</summary>\n\n\
         {snippet}\n\n\
         </details>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct RecordedCommenter {
        calls: Mutex<Vec<(String, u64, String)>>,
        fail: bool,
    }

    #[async_trait]
    impl ReleaseCommenter for RecordedCommenter {
        async fn comment(&self, repo: &str, release_id: u64, body: &str) -> Result<(), String> {
            self.calls.lock().expect("recorder").push((
                repo.to_owned(),
                release_id,
                body.to_owned(),
            ));
            if self.fail {
                Err("upstream".to_owned())
            } else {
                Ok(())
            }
        }
    }

    /// TDD: the comment body carries the canonical image URL, the studio
    /// remix link and the fenced README snippet.
    #[test]
    fn comment_body_shape() {
        let body = release_comment_body("https://oghi.dev", "acme/rocket", "v1.2.3");
        assert!(body.contains("https://oghi.dev/gh/acme/rocket.png?template=release-notes"));
        assert!(body.contains("#/app/studio?source=gh%2Facme/rocket"));
        assert!(body.contains("README banner snippet"));
        assert!(body.starts_with("OG preview for `v1.2.3`"));
    }

    /// TDD: the recorder seam captures exactly what the handler posts.
    #[tokio::test]
    async fn commenter_seam_records() {
        let recorder = RecordedCommenter::default();
        recorder
            .comment("acme/rocket", 42, "body")
            .await
            .expect("posts");
        assert_eq!(
            recorder.calls.lock().expect("recorder").as_slice(),
            [("acme/rocket".to_owned(), 42, "body".to_owned())]
        );
    }
}
