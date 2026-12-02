use std::{path::Path, process::Command};

pub(crate) fn parse_semver_tag(tag: &str) -> Option<(u32, u32, u32)> {
    let rest = tag.strip_prefix('v')?;
    if rest.contains('-') {
        return None;
    }
    let mut parts = rest.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub(crate) fn latest_compatible_tag<T: AsRef<str>>(
    tags: impl Iterator<Item = T>,
    min_version: (u32, u32, u32),
) -> Option<T> {
    tags.filter_map(|tag| {
        let version = parse_semver_tag(tag.as_ref())?;
        (version >= min_version).then_some((version, tag))
    })
    .max_by(|(a, tag_a), (b, tag_b)| a.cmp(b).then_with(|| tag_a.as_ref().cmp(tag_b.as_ref())))
    .map(|(_, tag)| tag)
}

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
    let output = git_in(source)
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

fn git_in(source: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C")
        .arg(source)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");
    git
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
            drop(fs::remove_dir_all(&path));
            fs::create_dir(&path).expect("create tag fixture");
            Self(path)
        }

        fn git(&self, args: &[&str]) {
            let output = git_in(&self.0)
                .args(["-c", "core.hooksPath=/dev/null"])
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
    fn ignores_releases_below_baseline() {
        let min = parse_semver_tag("v0.8.3").expect("baseline version");
        assert_eq!(latest_compatible_tag(["v0.8.1"].into_iter(), min), None);
        assert_eq!(
            latest_compatible_tag(["v0.8.1", "v0.8.3", "v0.9.0-rc1"].into_iter(), min),
            Some("v0.8.3")
        );
        assert_eq!(
            latest_compatible_tag(["v0.8.10", "v0.8.3", "v0.8.9"].into_iter(), min),
            Some("v0.8.10")
        );
    }

    #[test]
    fn validates_exact_tag_commit() {
        let repo = Repository::new();
        assert_eq!(verify_cached_tag(&repo.0, "v0.8.3"), Ok(()));
        let git_file = repo.0.join(".git");
        fs::write(&git_file, "gitdir: missing").expect("write broken Git metadata");
        let broken = verify_cached_tag(&repo.0, "v0.8.3").expect_err("broken Git metadata");
        assert!(broken.contains("refs/tags/v0.8.3"));
        fs::remove_file(git_file).expect("remove broken Git metadata");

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
