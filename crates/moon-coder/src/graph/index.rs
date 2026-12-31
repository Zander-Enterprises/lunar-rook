//! Reads the index that Graphify writes.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::Path;

use moon_protocol::coder_graph::{FileGraph, GraphLink, GraphSymbol};
use serde::Deserialize;
use serde_json::{json, Value};

/// The most an agent is told at once.
const MOST_MATCHES: usize = 5;
const MOST_USES: usize = 20;

#[derive(Debug, Default, Deserialize)]
pub(super) struct Index {
	#[serde(default)]
	nodes: Vec<Node>,
	#[serde(default, alias = "edges")]
	links: Vec<Link>,
}

#[derive(Debug, Deserialize)]
struct Node {
	id: String,
	#[serde(default)]
	label: String,
	#[serde(default)]
	source_file: Option<String>,
	/// `L12`.
	#[serde(default)]
	source_location: Option<String>,
	/// `code`, or what a comment talks about, such as `doc_ref`.
	#[serde(default)]
	file_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Link {
	source: String,
	target: String,
	#[serde(default)]
	relation: String,
}

impl Node {
	fn file(&self) -> Option<&str> {
		let file = self.source_file.as_deref()?;
		(!file.is_empty()).then_some(file)
	}

	fn line(&self) -> u32 {
		let line = self.source_location.as_deref().and_then(|at| at.strip_prefix('L'));
		line.and_then(|line| line.parse().ok()).unwrap_or(1)
	}

	/// A whole file, rather than something in it.
	fn is_file(&self) -> bool {
		self
			.file()
			.is_some_and(|file| !self.label.is_empty() && Path::new(file).ends_with(&self.label))
	}

	fn is_code(&self) -> bool {
		self.is_file() || self.file_type.as_deref().is_none_or(|kind| kind == "code")
	}

	fn place(&self) -> String {
		match self.file() {
			Some(file) if self.is_file() => file.to_owned(),
			Some(file) => format!("{} at {file}:{}", self.label, self.line()),
			None => self.label.clone(),
		}
	}
}

/// The files an answer of `Index::describe` names, undoing `Node::place`.
pub(super) fn files_named(answer: &Value) -> BTreeSet<String> {
	let matches = answer["matches"].as_array().into_iter().flatten();
	let places = matches.flat_map(|found| {
		let others = ["used_by", "uses"].iter().filter_map(|list| found[list].as_array());
		std::iter::once(&found["is"]).chain(others.flatten())
	});
	places.filter_map(Value::as_str).filter_map(file_of).collect()
}

fn file_of(place: &str) -> Option<String> {
	// `limited` ends a long list with how many it left out.
	if place.starts_with("and ") && place.ends_with(" more") {
		return None;
	}
	let at_line = place.rsplit_once(':').filter(|(_, line)| line.parse::<u32>().is_ok());
	let inside = at_line.and_then(|(before, _)| before.rsplit_once(" at "));
	Some(inside.map_or(place, |(_, file)| file).to_owned())
}

/// Being inside something is no use of it.
fn is_use(relation: &str) -> bool {
	!matches!(relation, "contains" | "method" | "case_of" | "declares")
}

impl Index {
	/// None there yet is an empty one.
	pub fn read(file: &Path) -> io::Result<Index> {
		let opened = match std::fs::File::open(file) {
			Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Index::default()),
			opened => opened?,
		};
		let mut index: Index = serde_json::from_reader(io::BufReader::new(opened))?;
		index.nodes.retain(Node::is_code);
		Ok(index)
	}

	/// Adds uses between files that Graphify doesn't see.
	pub fn add_links(&mut self, links: BTreeSet<(String, String)>) {
		let known: BTreeMap<String, String> = self
			.nodes
			.iter()
			.filter(|node| node.is_file())
			.filter_map(|node| Some((node.file()?.to_owned(), node.id.clone())))
			.collect();
		let mut ids = known;
		for (from, to) in links {
			let mut id_of = |file: String| {
				let nodes = &mut self.nodes;
				let id = ids.entry(file.clone()).or_insert_with(|| {
					let id = format!("file:{file}");
					nodes.push(Node {
						id: id.clone(),
						label: file.rsplit('/').next().unwrap_or(&file).to_owned(),
						source_file: Some(file),
						source_location: None,
						file_type: None,
					});
					id
				});
				id.clone()
			};
			let (source, target) = (id_of(from), id_of(to));
			self.links.push(Link {
				source,
				target,
				relation: "references".into(),
			});
		}
	}

	/// The files, and which use which.
	pub fn files(&self) -> (Vec<String>, Vec<GraphLink>) {
		let files: BTreeSet<&str> = self.nodes.iter().filter_map(Node::file).collect();
		let places: HashMap<&str, u32> = files.iter().zip(0..).map(|(file, at)| (*file, at)).collect();
		let of_node: HashMap<&str, u32> = self
			.nodes
			.iter()
			.filter_map(|node| Some((node.id.as_str(), *places.get(node.file()?)?)))
			.collect();
		let links = between(self.links.iter().filter(|link| is_use(&link.relation)), &of_node);
		(files.into_iter().map(str::to_owned).collect(), links)
	}

	/// What is in one file, and which of it uses or holds which.
	pub fn inside(&self, file: &str) -> FileGraph {
		let mut nodes: Vec<&Node> = self
			.nodes
			.iter()
			.filter(|node| node.file() == Some(file) && !node.is_file())
			.collect();
		nodes.sort_by_key(|node| node.line());
		let places: HashMap<&str, u32> = nodes.iter().zip(0..).map(|(node, at)| (node.id.as_str(), at)).collect();
		let symbols = nodes.iter().map(|node| GraphSymbol {
			name: node.label.clone(),
			line: node.line(),
		});
		FileGraph {
			symbols: symbols.collect(),
			links: between(self.links.iter(), &places),
		}
	}

	/// Use the tab's file links even when Graphify only indexed the symbols in a file.
	fn describe_file(&self, path: &str) -> Value {
		let (files, links) = self.files();
		let uses = |incoming: bool| {
			limited(links.iter().filter_map(|link| {
				let (own, other) = if incoming {
					(link.to, link.from)
				} else {
					(link.from, link.to)
				};
				(files[own as usize] == path).then(|| files[other as usize].clone())
			}))
		};
		json!({ "matches": [{ "is": path, "used_by": uses(true), "uses": uses(false) }], "found": 1 })
	}

	/// The word to look for in the text when asked about `name`, as the code
	/// writes it. `None` for a file, or for what is no name.
	pub fn word(&self, name: &str) -> Option<String> {
		let asked = name.trim();
		if self.nodes.iter().any(|node| node.file() == Some(asked)) {
			return None;
		}
		let wanted = plain(asked);
		let is_word = |text: &str| !text.is_empty() && text.chars().all(|letter| letter.is_alphanumeric() || letter == '_');
		let labels = || self.nodes.iter().map(|node| plain(&node.label));
		let as_asked = labels().find(|label| *label == wanted);
		let as_written = as_asked.or_else(|| labels().find(|label| label.eq_ignore_ascii_case(wanted)));
		let word = as_written.unwrap_or(wanted);
		is_word(word).then(|| word.to_owned())
	}

	/// What the index has on the exact `name`.
	pub fn known<'a>(&'a self, name: &str) -> Known<'a> {
		let is_it = |node: &&Node| plain(&node.label) == name;
		let ids: HashSet<&str> = self.nodes.iter().filter(is_it).map(|node| node.id.as_str()).collect();
		let uses = self
			.links
			.iter()
			.filter(|link| is_use(&link.relation) && ids.contains(link.target.as_str()));
		let mut by_file: HashMap<&str, Vec<&Node>> = HashMap::new();
		for node in &self.nodes {
			if let Some(file) = node.file() {
				by_file.entry(file).or_default().push(node);
			}
		}
		Known {
			users: uses.map(|link| link.source.as_str()).collect(),
			ids,
			by_file,
		}
	}

	/// What `name` is and what uses it, for an agent.
	pub fn describe(&self, name: &str) -> Value {
		let path = name.trim();
		if self.nodes.iter().any(|node| node.file() == Some(path)) {
			return self.describe_file(path);
		}
		let wanted = plain(path).to_lowercase();
		let plain = |label: &str| plain(label).to_lowercase();
		let mut matches: Vec<(bool, &Node)> = self
			.nodes
			.iter()
			.filter(|node| node.file().is_some() && !wanted.is_empty())
			.filter_map(|node| {
				let is_exact = plain(&node.label) == wanted;
				(is_exact || plain(&node.label).contains(&wanted)).then_some((is_exact, node))
			})
			.collect();
		matches.sort_by_key(|(is_exact, node)| (!is_exact, node.label.len()));
		let by_id: HashMap<&str, &Node> = self.nodes.iter().map(|node| (node.id.as_str(), node)).collect();
		let told = matches.iter().take(MOST_MATCHES).map(|(_, node)| {
			let uses = |is_incoming: bool| {
				let others = self
					.links
					.iter()
					.filter(|link| is_use(&link.relation))
					.filter_map(|link| {
						let (own, other) = match is_incoming {
							true => (&link.target, &link.source),
							false => (&link.source, &link.target),
						};
						let other = (*own == node.id).then(|| by_id.get(other.as_str()))??;
						other.file().map(|_| other.place())
					});
				limited(others)
			};
			json!({ "is": node.place(), "used_by": uses(true), "uses": uses(false) })
		});
		json!({ "matches": told.collect::<Vec<_>>(), "found": matches.len() })
	}
}

/// The definitions of a name, and what the index says uses them.
pub(super) struct Known<'a> {
	ids: HashSet<&'a str>,
	users: HashSet<&'a str>,
	by_file: HashMap<&'a str, Vec<&'a Node>>,
}

impl Known<'_> {
	/// How an agent is told of a line that mentions the name. `None` for the
	/// definition itself and for a user that the index has.
	pub fn unless_known(&self, file: &str, line: u64) -> Option<String> {
		let nodes = self.by_file.get(file).map(Vec::as_slice).unwrap_or_default();
		if nodes
			.iter()
			.any(|node| u64::from(node.line()) == line && self.ids.contains(node.id.as_str()))
		{
			return None;
		}
		// The index has where a thing starts and not where it ends.
		let before = nodes
			.iter()
			.filter(|node| !node.is_file() && u64::from(node.line()) <= line);
		let around = before.max_by_key(|node| node.line());
		let user = around.or_else(|| nodes.iter().find(|node| node.is_file()));
		if user.is_some_and(|node| self.users.contains(node.id.as_str())) {
			return None;
		}
		Some(match around {
			Some(node) => format!("{} at {file}:{line}", node.label),
			None => format!("{file}:{line}"),
		})
	}
}

/// A label or a question without what marks it as a method or a function.
fn plain(label: &str) -> &str {
	label.trim_start_matches('.').trim_end_matches("()")
}

pub(super) fn limited(places: impl Iterator<Item = String>) -> Vec<String> {
	let mut places: Vec<_> = places.collect::<BTreeSet<_>>().into_iter().collect();
	let left_out = places.len().saturating_sub(MOST_USES);
	places.truncate(MOST_USES);
	if left_out > 0 {
		places.push(format!("and {left_out} more"));
	}
	places
}

/// The links between nodes that have a place, each once.
fn between<'a>(links: impl Iterator<Item = &'a Link>, places: &HashMap<&str, u32>) -> Vec<GraphLink> {
	let found = links.filter_map(|link| {
		let from = *places.get(link.source.as_str())?;
		let to = *places.get(link.target.as_str())?;
		(from != to).then_some(GraphLink { from, to })
	});
	found.collect::<BTreeSet<_>>().into_iter().collect()
}
