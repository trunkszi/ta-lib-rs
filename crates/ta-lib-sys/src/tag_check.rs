use std::{path::Path, process::Command};

pub(crate) fn verify_cached_tag(source: &Path, expected_tag: &str) -> Result<(), String> {
    if !source.join(".git").exists() {
        return Ok(());
    }

    let tagged = commit(source, &format!("refs/tags/{expected_tag}^{{commit}}"))?;
    let head = commit(source, "HEAD")?;
    if tagged == head {
        Ok(())
    } else {
        Err(format!(
            "TA-Lib tag {expected_tag} resolves to {tagged}, but HEAD at {} is {head}",
            source.display()
        ))
    }
}

fn commit(source: &Path, revision: &str) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(source)
        .args(["rev-parse", "--verify", revision])
        .output()
        .map_err(|err| {
            format!(
                "run git rev-parse for {revision} at {}: {err}",
                source.display()
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "resolve {revision} at {}: {}",
            source.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let sha = std::str::from_utf8(&output.stdout).map_err(|err| {
        format!(
            "read git commit for {revision} at {}: {err}",
            source.display()
        )
    })?;
    Ok(sha.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use super::*;

    struct Repository(PathBuf);

    impl Repository {
        fn new() -> Self {
            let path =
                PathBuf::from(env!("OUT_DIR")).join(format!("tag-check-{}", std::process::id()));
            fs::create_dir(&path).expect("create tag fixture");
            Self(path)
        }

        fn git(&self, args: &[&str]) {
            let output = Command::new("git")
                .current_dir(&self.0)
                .args([
                    "-c",
                    "user.name=Tag Fixture",
                    "-c",
                    "user.email=fixture@example.com",
                ])
                .args(["-c", "commit.gpgSign=false", "-c", "tag.gpgSign=false"])
                .args(args)
                .output()
                .expect("run fixture git command");
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    impl Drop for Repository {
        fn drop(&mut self) {
            drop(fs::remove_dir_all(&self.0));
        }
    }

    #[test]
    fn validates_exact_tag_commit() {
        let repo = Repository::new();
        assert_eq!(verify_cached_tag(&repo.0, "v0.8.3"), Ok(()));

        repo.git(&["init", "--quiet", "--template="]);
        repo.git(&["commit", "--quiet", "--allow-empty", "-m", "release"]);
        repo.git(&["tag", "v0.8.3"]);
        repo.git(&["tag", "-a", "csharp-v0.8.3", "-m", "alias"]);

        assert_eq!(verify_cached_tag(&repo.0, "v0.8.3"), Ok(()));
        assert_eq!(verify_cached_tag(&repo.0, "csharp-v0.8.3"), Ok(()));

        let missing = verify_cached_tag(&repo.0, "v0.8.4").expect_err("missing tag");
        assert!(missing.contains("refs/tags/v0.8.4"));
        repo.git(&["commit", "--quiet", "--allow-empty", "-m", "after release"]);
        let mismatch = verify_cached_tag(&repo.0, "v0.8.3").expect_err("tag on older commit");
        assert!(mismatch.contains("v0.8.3") && mismatch.contains("HEAD"));
    }
}
