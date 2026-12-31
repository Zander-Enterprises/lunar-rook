use std::collections::BTreeSet;

use moon_protocol::coder_graph::{GraphLink, GraphSymbol};
use serde_json::json;

use super::index::Index;
use super::{godot, possible, CodeGraphs};
use crate::sandbox::WorkspaceSandbox;

pub(super) fn folder(path: &std::path::Path) -> std::sync::Arc<moon_core::WorkspaceFolderEntry> {
	let path = camino::Utf8PathBuf::from_path_buf(path.to_path_buf()).unwrap();
	let folder = moon_protocol::workspace::WorkspaceFolder {
		path: path.to_string(),
		name: "project".into(),
		host: moon_protocol::workspace::HostKind::Local,
		origin: moon_protocol::workspace::FolderOrigin::UserPicked,
	};
	std::sync::Arc::new(moon_core::WorkspaceFolderEntry {
		folder,
		host: std::sync::Arc::new(moon_core::LocalHost::new(path)),
	})
}

fn index() -> Index {
	let node = |id: &str, label: &str, file: &str, line: u32| json!({ "id": id, "label": label, "source_file": file, "source_location": format!("L{line}") });
	let link =
		|source: &str, target: &str, relation: &str| json!({ "source": source, "target": target, "relation": relation });
	let text = json!({
		"nodes": [
			node("a", "a.rs", "src/a.rs", 1),
			node("run", "run()", "src/a.rs", 9),
			node("help", ".help()", "src/a.rs", 3),
			node("b", "b.rs", "src/b.rs", 1),
			node("load", "load()", "src/b.rs", 5),
			{ "id": "std", "label": "std", "source_file": "" },
		],
		"edges": [
			link("a", "run", "contains"),
			link("run", "help", "calls"),
			link("run", "load", "calls"),
			link("run", "load", "references"),
			link("a", "b", "imports_from"),
			link("a", "std", "imports"),
			link("run", "gone", "calls"),
		],
	});
	serde_json::from_value(text).unwrap()
}

#[test]
fn files_use_each_other_as_what_is_in_them_does() {
	let (files, links) = index().files();
	assert_eq!(files, ["src/a.rs", "src/b.rs"]);
	assert_eq!(links, [GraphLink { from: 0, to: 1 }]);
}

#[test]
fn inside_a_file_are_its_functions_in_their_order() {
	let inside = index().inside("src/a.rs");
	let symbol = |name: &str, line| GraphSymbol {
		name: name.into(),
		line,
	};
	assert_eq!(inside.symbols, [symbol(".help()", 3), symbol("run()", 9)]);
	assert_eq!(inside.links, [GraphLink { from: 1, to: 0 }]);
	assert!(index().inside("src/none.rs").symbols.is_empty());
}

#[test]
fn a_class_is_linked_to_its_methods_and_comments_are_left_out() {
	let place = tempfile::tempdir().unwrap();
	let file = place.path().join("graph.json");
	let node = |id: &str, label: &str, kind: &str, line: u32| json!({ "id": id, "label": label, "file_type": kind, "source_file": "src/a.ts", "source_location": format!("L{line}") });
	let text = json!({
		"nodes": [
			node("a", "a.ts", "code", 1),
			node("note", "ADR-0114", "doc_ref", 2),
			node("list", "List", "code", 4),
			node("add", ".add()", "code", 5),
		],
		"links": [
			{ "source": "a", "target": "note", "relation": "references" },
			{ "source": "a", "target": "list", "relation": "contains" },
			{ "source": "list", "target": "add", "relation": "method" },
		],
	});
	std::fs::write(&file, text.to_string()).unwrap();
	let inside = Index::read(&file).unwrap().inside("src/a.ts");
	let names: Vec<&str> = inside.symbols.iter().map(|symbol| symbol.name.as_str()).collect();
	assert_eq!(names, ["List", ".add()"]);
	assert_eq!(inside.links, [GraphLink { from: 0, to: 1 }]);
}

#[test]
fn an_agent_hears_where_something_is_and_what_uses_it() {
	let told = index().describe("load");
	assert_eq!(told["matches"][0]["is"], "load() at src/b.rs:5");
	assert_eq!(told["matches"][0]["used_by"], json!(["run() at src/a.rs:9"]));
	// A method by its bare name, and a file by its path.
	assert_eq!(index().describe("help()")["matches"][0]["is"], ".help() at src/a.rs:3");
	assert_eq!(index().describe("src/a.rs")["matches"][0]["uses"], json!(["src/b.rs"]));
	assert_eq!(index().describe("nothing")["found"], 0);
	assert_eq!(index().describe("  ")["found"], 0);
}

#[test]
fn paths_use_the_same_links_as_the_graph_tab() {
	let index: Index = serde_json::from_value(json!({
		"nodes": [
			{"id":"file", "label":"src/lib.rs", "source_file":"one/src/lib.rs"},
			{"id":"a", "label":"run()", "source_file":"one/src/lib.rs"},
			{"id":"b", "label":"load()", "source_file":"two/src/lib.rs"},
		],
		"links": [
			{"source":"a", "target":"b", "relation":"calls"},
		],
	}))
	.unwrap();
	assert_eq!(index.inside("one/src/lib.rs").symbols.len(), 1);
	let first = index.describe("one/src/lib.rs");
	assert_eq!(first["found"], 1);
	assert_eq!(first["matches"][0]["is"], "one/src/lib.rs");
	assert_eq!(first["matches"][0]["uses"], json!(["two/src/lib.rs"]));
	let second = index.describe("two/src/lib.rs");
	assert_eq!(second["matches"][0]["used_by"], json!(["one/src/lib.rs"]));
}

#[test]
fn a_games_files_use_each_other_by_path_and_by_class() {
	let place = tempfile::tempdir().unwrap();
	let write = |file: &str, text: &str| {
		let file = place.path().join(file);
		std::fs::create_dir_all(file.parent().unwrap()).unwrap();
		std::fs::write(file, text).unwrap();
	};
	write("game/project.godot", "");
	write(
		"game/player.gd",
		"class_name Player extends Node\nvar hud := preload(\"res://ui/hud.tscn\")\n",
	);
	write("game/ui/hud.tscn", "[ext_resource path=\"res://ui/hud.gd\" id=\"1\"]\n");
	write(
		"game/ui/hud.gd",
		"# Player is only talked about here\nvar other: Player\nvar x = \"res://gone.gd\"\n",
	);
	write("game/ui/note.gd", "# Player\n");
	write("game/addons/other.gd", "var p: Player\n");
	write("outside.gd", "var p: Player\n");
	let link = |from: &str, to: &str| (from.to_owned(), to.to_owned());
	let expected = BTreeSet::from([
		link("game/player.gd", "game/ui/hud.tscn"),
		link("game/ui/hud.tscn", "game/ui/hud.gd"),
		link("game/ui/hud.gd", "game/player.gd"),
	]);
	assert_eq!(godot::links(place.path()), expected);

	let mut index = index();
	index.add_links(expected);
	index.add_links(BTreeSet::from([link("src/a.rs", "game/player.gd")]));
	let (files, links) = index.files();
	assert_eq!(files.len(), 5, "a known file isn't added again: {files:?}");
	assert_eq!(links.len(), 5);
}

#[tokio::test]
async fn automatic_indexing_requires_the_sandbox() {
	let place = tempfile::tempdir().unwrap();
	let project = place.path().join("project");
	std::fs::create_dir(&project).unwrap();
	let project = folder(&project);
	let sandbox = WorkspaceSandbox::default();
	let graphs = CodeGraphs::new(place.path().join("graphs"), sandbox.clone());
	assert!(!graphs.is_on(&project));
	assert!(graphs.files(&project).unwrap().obstacle.is_some());
	assert!(graphs.refresh(&project).await.is_err(), "there is no sandbox yet");
	assert!(graphs.answer(&project, "x").await.is_err());
}

/// With the real program, so it needs the network the first time.
#[tokio::test]
#[ignore = "downloads Graphify"]
async fn a_project_is_indexed_without_being_written_to() {
	let place = tempfile::tempdir().unwrap();
	let project = place.path().canonicalize().unwrap().join("project");
	std::fs::create_dir(&project).unwrap();
	std::fs::write(
		project.join("a.py"),
		"from b import two\n\ndef one():\n    return two()\n",
	)
	.unwrap();
	std::fs::write(project.join("b.py"), "def two():\n    return 2\n").unwrap();
	let entry = folder(&project);
	let sandbox = WorkspaceSandbox::default();
	sandbox.set_up(&place.path().join("state"));
	let graphs = CodeGraphs::new(place.path().canonicalize().unwrap().join("graphs"), sandbox);
	assert!(graphs.is_on(&entry));
	let answer = graphs.answer(&entry, "two").await.unwrap();
	assert_eq!(answer["found"], 1);
	let files = graphs.files(&entry).unwrap();
	assert_eq!(files.files, ["a.py", "b.py"]);
	assert_eq!(files.links, [GraphLink { from: 0, to: 1 }]);
	assert_eq!(std::fs::read_dir(&project).unwrap().count(), 2, "nothing was added");

	std::fs::write(
		project.join("b.py"),
		"def two():\n    return 2\n\ndef three():\n    return two()\n",
	)
	.unwrap();
	graphs.refresh(&entry).await.unwrap();
	assert_eq!(graphs.inside(&entry, "b.py").unwrap().symbols.len(), 2);
}

/// What an agent hears of `name` in a project with these files.
async fn told_with_text(index: &Index, files: &[(&str, &str)], name: &str) -> serde_json::Value {
	let place = tempfile::tempdir().unwrap();
	for (file, text) in files {
		let file = place.path().join(file);
		std::fs::create_dir_all(file.parent().unwrap()).unwrap();
		std::fs::write(file, text).unwrap();
	}
	let mut told = index.describe(name);
	let word = index.word(name).unwrap();
	let found = possible::mentions(place.path().to_str().unwrap(), &word).await;
	possible::add(&mut told, index, &word, found);
	told
}

/// `refresh_index` is called through a variable, which Graphify doesn't see.
fn index_that_misses_a_call() -> Index {
	let node = |id: &str, label: &str, file: &str, line: u32| json!({ "id": id, "label": label, "source_file": file, "source_location": format!("L{line}") });
	serde_json::from_value(json!({
		"nodes": [
			node("host", "host.rs", "src/host.rs", 1),
			node("refresh", ".refresh_index()", "src/host.rs", 2),
			node("known", "known()", "src/known.rs", 1),
			node("watch", "watch()", "src/watch.rs", 1),
		],
		"links": [{ "source": "known", "target": "refresh", "relation": "calls" }],
	}))
	.unwrap()
}

#[tokio::test]
async fn a_call_through_a_variable_is_a_possible_use() {
	let files = [
		("src/host.rs", "impl Host {\n\tfn refresh_index(&self) {}\n}\n"),
		("src/known.rs", "fn known() {\n\trefresh_index();\n}\n"),
		(
			"src/watch.rs",
			"fn watch(host: &Host) {\n\n\thost.refresh_index();\n}\n",
		),
		("notes.txt", "refresh_index_later\nrun refresh_index\n"),
	];
	for name in ["refresh_index", ".refresh_index()", "Refresh_Index"] {
		let told = told_with_text(&index_that_misses_a_call(), &files, name).await;
		assert_eq!(told["matches"][0]["used_by"], json!(["known() at src/known.rs:1"]));
		// Neither the definition nor the known use again, nor a longer name.
		assert_eq!(
			told["possible_uses"],
			json!(["notes.txt:2", "watch() at src/watch.rs:3"]),
			"{name}"
		);
		assert!(told.get("note").is_none(), "{told}");
	}
}

#[tokio::test]
async fn finding_no_use_is_not_told_as_proof() {
	let files = [("src/host.rs", "impl Host {\n\tfn refresh_index(&self) {}\n}\n")];
	let mut index = index_that_misses_a_call();
	let told = told_with_text(&index, &files, "refresh_index").await;
	assert!(told.get("note").is_none(), "it has a use: {told}");
	index = serde_json::from_value(json!({ "nodes": [{ "id": "r", "label": "refresh_index()", "source_file": "src/host.rs", "source_location": "L2" }] })).unwrap();
	let told = told_with_text(&index, &files, "refresh_index").await;
	assert_eq!(told["possible_uses"], json!([]));
	assert!(told["note"].as_str().unwrap().contains("does not prove"), "{told}");
}

#[tokio::test]
async fn a_common_name_gives_a_short_answer_that_says_so() {
	let many = "new\n".repeat(3000);
	let told = told_with_text(&index(), &[("src/many.rs", &many)], "new").await;
	let places = told["possible_uses"].as_array().unwrap();
	assert_eq!(places.len(), 21);
	assert!(places[20].as_str().unwrap().starts_with("and "), "{told}");
	assert!(told["note"].as_str().unwrap().contains("more places"), "{told}");
}

#[test]
fn a_failed_text_search_keeps_the_graphs_answer() {
	let index = index();
	let mut told = index.describe("load");
	possible::add(&mut told, &index, "load", None);
	assert_eq!(told["matches"], index.describe("load")["matches"]);
	assert!(told["note"].as_str().unwrap().contains("could not be searched"));
	assert!(told.get("possible_uses").is_none());
}

#[test]
fn only_a_name_is_looked_for_in_the_text() {
	assert_eq!(index().word("src/a.rs"), None);
	assert_eq!(index().word("  "), None);
	assert_eq!(index().word("what uses load"), None);
	assert_eq!(index().word("help()").as_deref(), Some("help"));
	assert_eq!(index().word("unknown_thing").as_deref(), Some("unknown_thing"));
}

#[test]
fn a_chat_measured_without_the_graph_is_not_told_of_it() {
	let told = "Read first.\nTo see how code relates, call `code_graph` first.\nThen write.";
	assert_eq!(super::without_mentions(told), "Read first.\nThen write.");
	assert!(!super::is_hidden(), "users always have it");
}
