//! The models a new install starts with (ADR 0152): which do each kind of work,
//! and which the user chooses from. They ship with the app, in
//! `zans-defaults.json`, and what the user chooses comes before them.
//! `scripts/save-defaults.mjs` writes that file.

use std::sync::{Arc, LazyLock};

use moon_protocol::coder_models::{
	CoderProviderConfig, CoderProviderLock, JobModels, ModelDefaults, ModelJob, ProviderKind, SubagentModelPick,
};
use serde::Deserialize;

/// The ones that ship. A test reads them, so a broken file never gets here.
static SHIPPED: LazyLock<Arc<ShippedModels>> =
	LazyLock::new(|| Arc::new(serde_json::from_str(include_str!("../zans-defaults.json")).unwrap_or_default()));

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShippedModels {
	name: String,
	/// The models to choose from, in their order.
	models: Vec<NamedModel>,
	/// For each kind of work, the preferred one first.
	jobs: Vec<NamedJob>,
	sub_agents: Option<NamedModel>,
	/// Each account's model for small jobs.
	small_jobs: Vec<NamedModel>,
}

/// A model and the account it runs on. Accounts have other ids on every PC, so
/// it goes by their kind, and for a server someone typed in by its address.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedModel {
	account: ProviderKind,
	#[serde(default)]
	address: Option<String>,
	model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedJob {
	job: ModelJob,
	models: Vec<NamedModel>,
}

impl NamedModel {
	fn is_on(&self, account: &CoderProviderConfig) -> bool {
		let bare = |address: &str| address.trim().trim_end_matches('/').to_owned();
		let is_there = self
			.address
			.as_deref()
			.is_none_or(|address| bare(address) == bare(&account.base_url));
		account.kind == self.account && is_there
	}

	/// The model on the user's own account, if they have one of the kind. One
	/// that is signed in comes first.
	fn on(&self, accounts: &[CoderProviderConfig]) -> Option<SubagentModelPick> {
		let mut fitting = accounts.iter().filter(|account| self.is_on(account));
		let ready = fitting.clone().find(|account| crate::offered_models::is_ready(account));
		let account = ready.or_else(|| fitting.next())?;
		Some(SubagentModelPick {
			provider: CoderProviderLock::User { id: account.id.clone() },
			model: self.model.clone(),
		})
	}
}

impl ShippedModels {
	pub fn shipped() -> Arc<ShippedModels> {
		SHIPPED.clone()
	}

	/// The part that fits the user's accounts.
	pub fn on(&self, accounts: &[CoderProviderConfig]) -> ModelDefaults {
		let on = |models: &[NamedModel]| models.iter().filter_map(|model| model.on(accounts)).collect();
		ModelDefaults {
			name: self.name.clone(),
			model_list: on(&self.models),
			job_models: self
				.jobs
				.iter()
				.map(|named| JobModels {
					job: named.job,
					models: on(&named.models),
				})
				.collect(),
		}
	}

	/// Gives new accounts their models for small jobs and sub-agents. Once,
	/// when an account is added: after that they are the user's to change.
	pub fn fill_new(&self, accounts: &mut [CoderProviderConfig], known: &[CoderProviderConfig]) {
		let is_new = |account: &CoderProviderConfig| known.iter().all(|other| other.id != account.id);
		let sub_agents = self.sub_agents.as_ref().and_then(|model| model.on(accounts));
		// The first account sub-agents can use serves the ones that were there.
		let had_sub_agents = self.sub_agents.as_ref().is_some_and(|model| model.on(known).is_some());
		for account in accounts {
			let is_new = is_new(account);
			if is_new && account.cheap_model.is_empty() {
				let small = self.small_jobs.iter().find(|model| model.is_on(account));
				account.cheap_model = small.map(|named| named.model.clone()).unwrap_or_default();
			}
			if account.subagent_model.is_none() && (is_new || !had_sub_agents) {
				account.subagent_model.clone_from(&sub_agents);
			}
		}
	}
}

#[cfg(test)]
pub(crate) mod tests {
	use super::*;

	fn account(id: &str, kind: ProviderKind, base_url: &str, has_api_key: bool) -> CoderProviderConfig {
		CoderProviderConfig {
			id: id.into(),
			label: id.into(),
			kind,
			base_url: base_url.into(),
			standard_model: String::new(),
			cheap_model: String::new(),
			payload_cap_mb: None,
			subagent_model: None,
			has_api_key,
		}
	}

	pub(crate) fn defaults() -> Arc<ShippedModels> {
		let text = r#"{
			"name": "Test Defaults",
			"models": [
				{ "account": "claude_code", "model": "opus" },
				{ "account": "chat_gpt", "model": "gpt-6-astra" }
			],
			"jobs": [
				{ "job": "coding", "models": [{ "account": "claude_code", "model": "sonnet" }] },
				{ "job": "3d", "models": [{ "account": "chat_gpt", "model": "gpt-6-astra" }] }
			],
			"sub_agents": { "account": "custom", "address": "https://gateway.example/v1", "model": "flash" },
			"small_jobs": [{ "account": "claude_code", "model": "haiku" }]
		}"#;
		Arc::new(serde_json::from_str(text).unwrap())
	}

	fn pick(id: &str, model: &str) -> SubagentModelPick {
		SubagentModelPick {
			provider: CoderProviderLock::User { id: id.into() },
			model: model.into(),
		}
	}

	#[test]
	fn the_ones_that_ship_can_be_read() {
		let shipped: ShippedModels = serde_json::from_str(include_str!("../zans-defaults.json")).unwrap();
		assert_eq!(*ShippedModels::shipped(), shipped);
		assert!(!shipped.name.is_empty() && !shipped.models.is_empty() && !shipped.jobs.is_empty());
		let named = shipped
			.models
			.iter()
			.chain(shipped.jobs.iter().flat_map(|job| &job.models));
		for named in named.chain(&shipped.sub_agents).chain(&shipped.small_jobs) {
			// Any server at all would do otherwise, and get the user's work.
			assert!(
				named.account != ProviderKind::Custom || named.address.is_some(),
				"{named:?}"
			);
		}
	}

	#[test]
	fn only_what_the_accounts_can_run_is_used() {
		let accounts = [
			account("signed-out", ProviderKind::ChatGpt, "", false),
			account("gpt", ProviderKind::ChatGpt, "", true),
		];
		let found = defaults().on(&accounts);
		assert_eq!(found.model_list, vec![pick("gpt", "gpt-6-astra")]);
		assert_eq!(found.job_models[0].models, vec![]);
		assert_eq!(found.job_models[1].models, vec![pick("gpt", "gpt-6-astra")]);
		assert_eq!(defaults().on(&[]).model_list, vec![]);
	}

	#[test]
	fn an_account_gets_its_models_once_when_it_is_added() {
		let defaults = defaults();
		let mut accounts = vec![account("c", ProviderKind::ClaudeCode, "claude", false)];
		defaults.fill_new(&mut accounts, &[]);
		assert_eq!(accounts[0].cheap_model, "haiku");
		assert_eq!(accounts[0].subagent_model, None);

		// Another server is not the one that is meant.
		let known = accounts.clone();
		accounts.push(account("other", ProviderKind::Custom, "https://other.example/v1", true));
		defaults.fill_new(&mut accounts, &known);
		assert!(accounts.iter().all(|account| account.subagent_model.is_none()));

		let known = accounts.clone();
		accounts.push(account("gw", ProviderKind::Custom, "https://gateway.example/v1/", true));
		defaults.fill_new(&mut accounts, &known);
		assert!(accounts
			.iter()
			.all(|account| account.subagent_model == Some(pick("gw", "flash"))));

		// What the user cleared later stays so.
		accounts[0].cheap_model.clear();
		accounts[0].subagent_model = None;
		let known = accounts.clone();
		defaults.fill_new(&mut accounts, &known);
		assert_eq!(
			(accounts[0].cheap_model.as_str(), &accounts[0].subagent_model),
			("", &None)
		);
	}
}
