use super::{LocalHost, ShellTarget};
use moon_protocol::{coder_mcp::GRAPHIFY_PACKAGE, fs::CodeGraph, MoonError, MoonResult};
use tokio::process::Command;

async fn exists(host: &LocalHost) -> MoonResult<bool> {
	let output = host.root.join("graphify-out");
	for candidate in [&output, &output.join("graph.json")] {
		match tokio::fs::symlink_metadata(candidate).await {
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
			Err(e) => return Err(e.into()),
			Ok(meta) if meta.is_symlink() => {
				return Err(MoonError::PermissionDenied(format!(
					"Refusing graph symlink {candidate}"
				)))
			}
			Ok(_) => {}
		}
	}
	Ok(true)
}

async fn run(host: &LocalHost, args: &[&str]) -> MoonResult<()> {
	let mut command = match host.shell_target().await {
		ShellTarget::Host => {
			let mut cmd = Command::new("uvx");
			cmd
				.current_dir(&host.root)
				.env("GRAPHIFY_BACKEND", "none")
				.env("GRAPHIFY_MAX_WORKERS", "2")
				.env("GRAPHIFY_VIZ_NODE_LIMIT", "20000");
			cmd
		}
		ShellTarget::Container {
			container_name,
			server_root,
			..
		} => {
			let mut cmd = Command::new("docker");
			cmd.args([
				"exec",
				"-e",
				"GRAPHIFY_BACKEND=none",
				"-e",
				"GRAPHIFY_MAX_WORKERS=2",
				"-e",
				"GRAPHIFY_VIZ_NODE_LIMIT=20000",
				"-w",
				server_root.as_str(),
				&container_name,
				"uvx",
			]);
			cmd
		}
	};
	command
		.args(["--no-config", "--from", GRAPHIFY_PACKAGE, "graphify"])
		.args(args);
	let result = command
		.kill_on_drop(true)
		.output()
		.await
		.map_err(|e| MoonError::IoError(format!("Graphify requires uvx in the workspace: {e}")))?;
	if !result.status.success() {
		let stderr = String::from_utf8_lossy(&result.stderr);
		let detail = stderr.lines().rev().take(4).collect::<Vec<_>>();
		return Err(MoonError::IoError(format!(
			"Graphify failed ({}): {}",
			result.status,
			detail.into_iter().rev().collect::<Vec<_>>().join("\n")
		)));
	}
	Ok(())
}

fn theme_map(html: &str) -> Option<String> {
	if !html.contains("graphify-theme-init") || html.contains("rook-graph-theme") {
		return None;
	}
	let (head, body) = html.split_once("</head>")?;
	// Graphify paints the large graph canvas with a literal dark colour.
	let css = include_str!("graph.css");
	let page = format!(r#"{head}<style id="rook-graph-theme">{css}</style></head>{body}"#);
	Some(page.replace("bg: '#0f0f1a'", "bg: '#000000'"))
}

async fn theme_export(host: &LocalHost) -> MoonResult<()> {
	let path = host.root.join("graphify-out/graph.html");
	if !tokio::fs::try_exists(&path).await? {
		return Ok(());
	}
	let path = host.resolve(&path)?;
	tokio::task::spawn_blocking(move || {
		use std::io::Write;
		let Some(page) = theme_map(&std::fs::read_to_string(&path)?) else {
			return Ok(());
		};
		let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
		temp.write_all(page.as_bytes())?;
		temp.persist(path).map_err(MoonError::io)?;
		Ok(())
	})
	.await
	.map_err(|err| MoonError::Internal(err.to_string()))?
}

pub(super) async fn refresh(host: &LocalHost, if_missing: bool) -> MoonResult<()> {
	let _guard = host.graph_build.lock().await;
	if exists(host).await? && if_missing {
		return Ok(());
	}
	// Clustering is expensive. Only projects with an exported browser
	// map need the community layout on every update.
	if tokio::fs::try_exists(host.root.join("graphify-out/graph.html")).await? {
		run(host, &["update", "."]).await?;
		return theme_export(host).await;
	}
	run(host, &["update", ".", "--no-cluster"]).await
}

pub(super) async fn load(host: &LocalHost, build: bool) -> MoonResult<Option<CodeGraph>> {
	let _guard = host.graph_build.lock().await;
	if !exists(host).await? && !build {
		return Ok(None);
	}
	if build {
		run(host, &["extract", ".", "--code-only"]).await?;
	}
	let path = host.root.join("graphify-out/graph.json");
	let resolved = host.resolve(&path)?;
	tokio::task::spawn_blocking(move || {
		let file = std::fs::File::open(resolved)?;
		if !file.metadata()?.is_file() {
			return Err(MoonError::invalid("Expected a regular graph.json file"));
		}
		serde_json::from_reader(std::io::BufReader::new(file))
			.map(Some)
			.map_err(|e| MoonError::invalid(format!("Cannot read graph.json: {e}")))
	})
	.await
	.map_err(|e| MoonError::Internal(e.to_string()))?
}

#[cfg(test)]
mod tests {
	use super::*;
	use camino::Utf8PathBuf;

	#[test]
	fn themes_only_graphify_exports_once() {
		assert!(theme_map("<head></head>").is_none());
		let html = r#"<head><script id="graphify-theme-init"></script></head>bg: '#0f0f1a'"#;
		let page = theme_map(html).unwrap();
		assert!(page.contains("bg: '#000000'"));
		assert!(page.contains("color-scheme: light"));
		assert!(theme_map(&page).is_none());
	}

	#[tokio::test]
	async fn reads_graph_without_starting_an_indexer() {
		let dir = tempfile::tempdir().unwrap();
		let host = LocalHost::new(Utf8PathBuf::from_path_buf(dir.path().canonicalize().unwrap()).unwrap());
		assert!(load(&host, false).await.unwrap().is_none());
		let output = host.root.join("graphify-out");
		std::fs::create_dir(&output).unwrap();
		let path = output.join("graph.json");
		std::fs::write(&path, "bad").unwrap();
		assert!(load(&host, false).await.is_err());
		std::fs::write(path, r#"{"nodes":[{"id":"a","label":"A","community":4}],"links":[]}"#).unwrap();
		assert_eq!(load(&host, false).await.unwrap().unwrap().nodes[0].label, "A");
	}
}
