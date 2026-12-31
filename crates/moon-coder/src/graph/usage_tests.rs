use std::path::Path;
use std::sync::Arc;

use moon_core::WorkspaceFolderEntry;
use moon_protocol::coder_graph::{GraphChatUsage, GraphUsage};
use serde_json::{json, Value};

use super::usage::{sum, tokens_in};
use super::{index, Chat, ChatFiles, CodeGraphs, FileRead};
use crate::sandbox::WorkspaceSandbox;

const PROJECT: &str = "/home/someone/secret-project";

fn graphs(root: &Path) -> CodeGraphs {
	CodeGraphs::new(root.to_path_buf(), WorkspaceSandbox::default())
}

fn chat() -> Chat {
	Chat {
		project: PROJECT.into(),
		root: PROJECT.into(),
		files: ChatFiles::new(),
	}
}

fn answer() -> Value {
	json!({ "found": 1, "matches": [{
		"is": "load_settings() at src/settings.rs:12",
		"used_by": ["src/main.rs", "start() at src/start.rs:3", "and 4 more"],
		"uses": ["look at home.rs"],
	}] })
}

/// A lookup, as `code_graph` counts one.
async fn look_up(graphs: &CodeGraphs, chat: &Chat, answer: Option<&Value>) {
	graphs.count_lookup(chat, answer).unwrap().await.unwrap();
}

async fn read(graphs: &CodeGraphs, chat: &Chat, path: &str) {
	read_some(graphs, chat, path, 0).await;
}

/// A read that showed the agent `shown` bytes.
async fn read_some(graphs: &CodeGraphs, chat: &Chat, path: &str, shown: usize) {
	let file = &Path::new(PROJECT).join(path);
	graphs
		.count_tool(chat, "read_file", Some(FileRead { file, shown }))
		.unwrap()
		.await
		.unwrap();
}

#[test]
fn an_answer_names_files_and_nothing_else() {
	let files: Vec<String> = index::files_named(&answer()).into_iter().collect();
	assert_eq!(
		files,
		["look at home.rs", "src/main.rs", "src/settings.rs", "src/start.rs"]
	);
}

#[tokio::test]
async fn lookups_are_counted_apart() {
	let place = tempfile::tempdir().unwrap();
	let graphs = graphs(place.path());
	let chat = chat();
	let unused = json!({ "found": 1, "matches": [{ "is": "a.rs", "used_by": [], "uses": [] }] });
	let nothing = json!({ "found": 0, "matches": [] });
	for answered in [Some(&answer()), Some(&unused), Some(&nothing), None] {
		look_up(&graphs, &chat, answered).await;
	}
	let usage = graphs.usage(PROJECT);
	let tokens: usize = [answer(), unused, nothing]
		.iter()
		.map(|a| a.to_string().len().div_ceil(4))
		.sum();
	assert_eq!(
		usage,
		GraphUsage {
			answered: 2,
			empty: 1,
			failed: 1,
			without_used_by: 1,
			answer_tokens: tokens as u32,
			..GraphUsage::default()
		}
	);
}

#[tokio::test]
async fn a_named_file_counts_once_for_the_chat_that_was_told_of_it() {
	let place = tempfile::tempdir().unwrap();
	let graphs = graphs(place.path());
	let (told, other) = (chat(), chat());
	look_up(&graphs, &told, Some(&answer())).await;

	read(&graphs, &told, "src/other.rs").await;
	read(&graphs, &other, "src/main.rs").await;
	read(&graphs, &told, "/somewhere/else/src/main.rs").await;
	assert_eq!(graphs.usage(PROJECT).followed, 0);

	// Every way a tool writes a path, and each file a second time.
	read(&graphs, &told, "src/main.rs").await;
	read(&graphs, &told, "./src/main.rs").await;
	read(&graphs, &told, &format!("{PROJECT}/src/settings.rs")).await;
	read(&graphs, &told, "src/start.rs").await;
	// Told of them again, the chat still counts each once.
	look_up(&graphs, &told, Some(&answer())).await;
	read(&graphs, &told, "src/main.rs").await;

	let usage = graphs.usage(PROJECT);
	assert_eq!((usage.followed, usage.reads), (3, 8));
}

#[tokio::test]
async fn a_deleted_chats_names_are_dropped_and_stay_dropped() {
	let place = tempfile::tempdir().unwrap();
	let graphs = graphs(place.path());
	let chat = chat();
	// What a task still running holds.
	let held = chat.clone();
	look_up(&graphs, &chat, Some(&answer())).await;
	assert_eq!(held.files.held(), Some(4));
	chat.files.close();
	assert_eq!(held.files.held(), None);
	// Any number of other chats may be deleted before that task gets here.
	for _ in 0..1000 {
		ChatFiles::new().close();
	}
	// A lookup that ends late, and one that starts late.
	look_up(&graphs, &held, Some(&answer())).await;
	read(&graphs, &held, "src/main.rs").await;
	assert_eq!(held.files.held(), None);
	let usage = graphs.usage(PROJECT);
	assert_eq!((usage.answered, usage.reads, usage.followed), (2, 1, 0));
}

#[tokio::test]
async fn a_path_with_two_dots_is_read_but_never_a_follow_up() {
	let place = tempfile::tempdir().unwrap();
	let graphs = graphs(place.path());
	let chat = chat();
	look_up(&graphs, &chat, Some(&answer())).await;
	read(&graphs, &chat, "src/../src/main.rs").await;
	read(&graphs, &chat, "link/../src/main.rs").await;
	let usage = graphs.usage(PROJECT);
	assert_eq!((usage.reads, usage.followed), (2, 0));
	// An answer that names one holds no name for it.
	let dotted = json!({ "found": 1, "matches": [{ "is": "../x.rs", "used_by": [], "uses": [] }] });
	let fresh = self::chat();
	look_up(&graphs, &fresh, Some(&dotted)).await;
	assert_eq!(fresh.files.held(), Some(0));
}

#[tokio::test]
async fn a_read_without_a_file_is_no_follow_up() {
	let place = tempfile::tempdir().unwrap();
	let graphs = graphs(place.path());
	let chat = chat();
	look_up(&graphs, &chat, Some(&answer())).await;
	graphs.count_tool(&chat, "read_file", None).unwrap().await.unwrap();
	let usage = graphs.usage(PROJECT);
	assert_eq!((usage.reads, usage.followed), (1, 0));
}

#[tokio::test]
async fn the_same_name_in_another_folder_is_another_file() {
	let place = tempfile::tempdir().unwrap();
	let graphs = graphs(place.path());
	let mut chat = chat();
	chat.root = "/trees/fix".into();
	look_up(&graphs, &chat, Some(&answer())).await;
	// `read` is in the project itself, not where this lookup was answered.
	read(&graphs, &chat, "src/main.rs").await;
	assert_eq!(graphs.usage(PROJECT).followed, 0);
	read(&graphs, &chat, "/trees/fix/src/main.rs").await;
	assert_eq!(graphs.usage(PROJECT).followed, 1);
}

#[tokio::test]
async fn searches_and_reads_are_counted_and_nothing_else() {
	let place = tempfile::tempdir().unwrap();
	let graphs = graphs(place.path());
	let chat = chat();
	for tool in ["grep", "Glob", "glob"] {
		graphs.count_tool(&chat, tool, None).unwrap().await.unwrap();
	}
	// A shell command may read, but which one does can't be told reliably.
	for tool in ["bash", "list_dir", "write_file", "code_graph"] {
		assert!(graphs.count_tool(&chat, tool, None).is_none());
	}
	let usage = graphs.usage(PROJECT);
	assert_eq!((usage.searches, usage.reads), (3, 0));
}

#[tokio::test]
async fn totals_survive_a_restart_and_hold_only_numbers() {
	let place = tempfile::tempdir().unwrap();
	let before = graphs(place.path());
	let chat = chat();
	look_up(&before, &chat, Some(&answer())).await;
	read(&before, &chat, "src/main.rs").await;

	let after = graphs(place.path());
	assert_eq!(after.usage(PROJECT), before.usage(PROJECT));
	assert_eq!(after.usage(PROJECT).followed, 1);
	let stored = std::fs::read(after.usage_path(PROJECT)).unwrap();
	let text = String::from_utf8(stored).unwrap();
	for private in ["secret", "someone", "src", "main", "load_settings", "home"] {
		assert!(!text.contains(private), "{private}: {text}");
	}
	let stored: serde_json::Map<String, Value> = serde_json::from_str(&text).unwrap();
	assert!(stored.values().all(Value::is_u64), "{stored:?}");
}

#[tokio::test]
async fn damaged_totals_start_from_zero() {
	let place = tempfile::tempdir().unwrap();
	let graphs = graphs(place.path());
	let chat = chat();
	graphs.count_lookup(&chat, None).unwrap().await.unwrap();
	std::fs::write(graphs.usage_path(PROJECT), "{\"answered\": 3").unwrap();
	assert_eq!(graphs.usage(PROJECT), GraphUsage::default());
	graphs.count_lookup(&chat, None).unwrap().await.unwrap();
	assert_eq!(graphs.usage(PROJECT).failed, 1);
}

#[tokio::test]
async fn totals_that_cant_be_stored_fail_nothing() {
	let place = tempfile::tempdir().unwrap();
	let file = place.path().join("not-a-folder");
	std::fs::write(&file, "").unwrap();
	let graphs = graphs(&file);
	graphs.count_lookup(&chat(), None).unwrap().await.unwrap();
	assert_eq!(graphs.usage(PROJECT), GraphUsage::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn chats_at_once_lose_no_counts() {
	let place = tempfile::tempdir().unwrap();
	// As two windows with the same project.
	let windows = [graphs(place.path()), graphs(place.path())];
	let counts: Vec<_> = (0..100)
		.map(|at| windows[at % 2].count_lookup(&chat(), None).unwrap())
		.collect();
	for count in counts {
		count.await.unwrap();
	}
	assert_eq!(windows[0].usage(PROJECT).failed, 100);
}

#[test]
fn totals_stop_at_the_most_they_hold() {
	let most = GraphUsage {
		answered: u32::MAX,
		empty: u32::MAX,
		failed: u32::MAX,
		without_used_by: u32::MAX,
		answer_tokens: u32::MAX,
		followed: u32::MAX,
		searches: u32::MAX,
		reads: u32::MAX,
	};
	assert_eq!(sum(most, most), most);
}

/// Every message and field of the warnings raised while `work` runs.
fn warnings(work: impl FnOnce()) -> String {
	use std::sync::{Arc, Mutex};
	use tracing::field::{Field, Visit};
	use tracing::{span, Event, Metadata, Subscriber};

	struct Kept(Arc<Mutex<String>>);
	impl Visit for Kept {
		fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
			self.0.lock().unwrap().push_str(&format!("{}={value:?};", field.name()));
		}
	}
	impl Subscriber for Kept {
		fn enabled(&self, metadata: &Metadata<'_>) -> bool {
			*metadata.level() == tracing::Level::WARN
		}
		fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
			span::Id::from_u64(1)
		}
		fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
		fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
		fn event(&self, event: &Event<'_>) {
			event.record(&mut Kept(self.0.clone()));
		}
		fn enter(&self, _: &span::Id) {}
		fn exit(&self, _: &span::Id) {}
	}

	let text = Arc::new(Mutex::new(String::new()));
	tracing::subscriber::with_default(Kept(text.clone()), || {
		// Another test may have met the warning with no one listening.
		tracing::callsite::rebuild_interest_cache();
		work();
	});
	let text = text.lock().unwrap().clone();
	text
}

#[test]
fn warnings_about_the_totals_hold_neither_their_text_nor_a_path() {
	let place = tempfile::Builder::new().prefix("private-place").tempdir().unwrap();
	let graphs = graphs(place.path());
	let file = graphs.usage_path(PROJECT);

	// Missing totals are no fault.
	let said = warnings(|| assert_eq!(graphs.usage(PROJECT), GraphUsage::default()));
	assert_eq!(said, "");

	std::fs::create_dir_all(file.parent().unwrap()).unwrap();
	for damaged in ["load_settings private-text", r#"{"answered":"private-text"}"#] {
		std::fs::write(&file, damaged).unwrap();
		let said = warnings(|| assert_eq!(graphs.usage(PROJECT), GraphUsage::default()));
		assert!(said.contains("damaged"), "{said}");
		for private in ["private", "secret", "load_settings"] {
			assert!(!said.contains(private), "{said}");
		}
	}

	// A folder where the file should be can't be read.
	std::fs::remove_file(&file).unwrap();
	std::fs::create_dir(&file).unwrap();
	let said = warnings(|| assert_eq!(graphs.usage(PROJECT), GraphUsage::default()));
	assert!(said.contains("can't be read"), "{said}");
	for private in ["private", "secret", "usage.json"] {
		assert!(!said.contains(private), "{said}");
	}
}

/// A folder with files of a known size.
fn folder_with(files: &[(&str, usize)]) -> (tempfile::TempDir, Arc<WorkspaceFolderEntry>) {
	let place = tempfile::tempdir().unwrap();
	for (name, bytes) in files {
		std::fs::write(place.path().join(name), "x".repeat(*bytes)).unwrap();
	}
	let entry = super::tests::folder(place.path());
	(place, entry)
}

fn names(files: &[&str]) -> Value {
	let matches: Vec<Value> = files.iter().map(|file| json!({ "is": file })).collect();
	json!({ "found": files.len(), "matches": matches })
}

#[tokio::test]
async fn a_chat_is_told_how_much_of_the_named_files_it_read() {
	let place = tempfile::tempdir().unwrap();
	let graphs = graphs(place.path());
	let (_files, folder) = folder_with(&[("a.rs", 400), ("b.rs", 800), ("c.rs", 1200)]);
	let chat = chat();
	// Read before any answer named it, it was not avoided either.
	read_some(&graphs, &chat, "c.rs", 1200).await;

	let answer = names(&["a.rs", "b.rs", "c.rs", "gone.rs"]);
	for _ in 0..2 {
		look_up(&graphs, &chat, Some(&answer)).await;
		graphs.measure(&chat, &folder, &answer).await;
	}
	let usage = chat.files.usage();
	assert_eq!((usage.named_tokens, usage.read_tokens), (600, 300), "each file once");
	assert_eq!(usage.counts.answered, 2);
	assert_eq!(usage.counts.answer_tokens, 2 * tokens_in(answer.to_string().len()));

	// A part of one, and more than all of another.
	read_some(&graphs, &chat, "a.rs", 40).await;
	read_some(&graphs, &chat, "b.rs", 700).await;
	read_some(&graphs, &chat, "b.rs", 700).await;
	read_some(&graphs, &chat, "elsewhere.rs", 4000).await;
	assert_eq!(chat.files.usage().read_tokens, 300 + 10 + 200);

	// Another chat of the project has its own, and a deleted one has none.
	assert_eq!(self::chat().files.usage(), GraphChatUsage::default());
	chat.files.close();
	assert_eq!(chat.files.usage(), GraphChatUsage::default());
}
