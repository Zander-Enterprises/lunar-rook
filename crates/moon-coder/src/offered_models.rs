//! The models an agent may start a session with, found by the name a person
//! would use ("astra", "Claude Opus"). They are the ones the user chooses
//! from (ADR 0139), so an agent can't reach for one they left out.

use moon_protocol::coder_models::{CoderProviderConfig, CoderProviderLock, ModelJob, ProviderKind, SubagentModelPick};

use crate::models::{CoderModels, SessionModel};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OfferedModel {
	pub pick: SessionModel,
	/// The account's name, as the user calls it.
	pub account: String,
}

impl CoderModels {
	/// The user's own list; without one, the models that ship for their
	/// accounts, and the chosen model of each.
	pub(crate) fn offered(&self) -> Vec<OfferedModel> {
		let mut offered: Vec<OfferedModel> = Vec::new();
		let mut add = |provider: Option<&CoderProviderConfig>, model: &str| {
			let usable = provider.is_none_or(is_ready);
			let known = offered
				.iter()
				.any(|other| other.pick.model == model && is_same_account(self, &other.pick, provider));
			if usable && !known && !model.is_empty() {
				offered.push(OfferedModel {
					pick: SessionModel {
						provider: provider.map(|p| p.id.clone()),
						model: model.to_owned(),
					},
					account: provider.map_or("Hugging Face", |p| p.label.as_str()).to_owned(),
				});
			}
		};
		if !self.model_list.is_empty() {
			for listed in self.model_list.iter() {
				match &listed.provider {
					CoderProviderLock::Hf => add(None, &listed.model),
					CoderProviderLock::User { id } => {
						if let Some(provider) = self.provider(id) {
							add(Some(provider), &listed.model);
						}
					}
				}
			}
			return offered;
		}
		let shipped = self.shipped.on(&self.providers).model_list;
		for listed in &shipped {
			if let CoderProviderLock::User { id } = &listed.provider {
				add(self.provider(id), &listed.model);
			}
		}
		// There is one Claude sign-in, so what ships for it is for every entry.
		let is_claude = |pick: &SubagentModelPick| {
			let CoderProviderLock::User { id } = &pick.provider else {
				return false;
			};
			self.provider(id).is_some_and(|p| p.kind == ProviderKind::ClaudeCode)
		};
		let has_claude = shipped.iter().any(is_claude);
		for provider in &self.providers {
			if provider.kind == ProviderKind::ClaudeCode && !has_claude {
				for alias in crate::claude_cli::NEWEST {
					add(Some(provider), alias);
				}
			}
			add(Some(provider), &provider.standard_model);
		}
		offered
	}

	/// The model a new session gets: the one named, else the user's for its
	/// `job`. Neither leaves it to the one new chats start with.
	pub(crate) fn for_worker(&self, wanted: Option<&str>, job: Option<ModelJob>) -> Result<Option<SessionModel>, String> {
		match wanted.map(str::trim).filter(|wanted| !wanted.is_empty()) {
			Some(wanted) => self.find_offered(wanted).map(|model| Some(model.pick)),
			// A worker is a whole session, so a Claude plan will do.
			None => Ok(job.and_then(|job| self.model_for_job(job, true))),
		}
	}

	/// The offered model `wanted` means. The error names the choices.
	pub(crate) fn find_offered(&self, wanted: &str) -> Result<OfferedModel, String> {
		let offered = self.offered();
		let key = plain(wanted);
		let is_exact = |m: &&OfferedModel| names(m).iter().any(|name| plain(name) == key);
		if let Some(exact) = offered.iter().find(is_exact) {
			return Ok(exact.clone());
		}
		let close: Vec<&OfferedModel> = offered
			.iter()
			.filter(|m| !key.is_empty() && names(m).iter().any(|name| plain(name).contains(&key)))
			.collect();
		match close.as_slice() {
			[only] => Ok((*only).clone()),
			_ => Err(format!(
				"`{wanted}` is {} model. Choose one of: {}",
				if close.is_empty() {
					"not an available"
				} else {
					"more than one"
				},
				describe(if close.is_empty() {
					offered.iter().collect()
				} else {
					close
				})
			)),
		}
	}
}

/// `gpt-6-astra (ChatGPT), opus (Claude)`.
pub(crate) fn describe<'a>(models: impl IntoIterator<Item = &'a OfferedModel>) -> String {
	let named: Vec<String> = models
		.into_iter()
		.map(|m| format!("{} ({})", m.pick.model, m.account))
		.collect();
	if named.is_empty() {
		return "none, because no account is set up".to_owned();
	}
	named.join(", ")
}

/// What people call it: its id, the id without its owner, and either with
/// the account in front ("Claude Opus").
fn names(model: &OfferedModel) -> Vec<String> {
	let id = &model.pick.model;
	let short = id.rsplit('/').next().unwrap_or(id);
	vec![
		id.clone(),
		short.to_owned(),
		format!("{} {id}", model.account),
		format!("{} {short}", model.account),
		format!("{id} ({})", model.account),
	]
}

/// Letters and digits only, so "GPT 6 Astra" is `gpt-6-astra`.
fn plain(name: &str) -> String {
	name
		.chars()
		.filter(char::is_ascii_alphanumeric)
		.collect::<String>()
		.to_lowercase()
}

pub(crate) fn is_ready(provider: &CoderProviderConfig) -> bool {
	provider.kind == ProviderKind::ClaudeCode
		|| provider.has_api_key
		|| crate::runner::is_local_base_url(&provider.base_url)
}

/// There is one Claude sign-in on a computer, so every Claude entry is the
/// same account.
fn is_same_account(models: &CoderModels, pick: &SessionModel, provider: Option<&CoderProviderConfig>) -> bool {
	if pick.provider.as_deref() == provider.map(|p| p.id.as_str()) {
		return true;
	}
	let other = pick.provider.as_deref().and_then(|id| models.provider(id));
	let is_claude = |p: Option<&CoderProviderConfig>| p.is_some_and(|p| p.kind == ProviderKind::ClaudeCode);
	is_claude(other) && is_claude(provider)
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;

	use super::*;

	fn provider(id: &str, label: &str, kind: ProviderKind, standard: &str, key: bool) -> CoderProviderConfig {
		CoderProviderConfig {
			id: id.into(),
			label: label.into(),
			kind,
			base_url: "https://a.example".into(),
			standard_model: standard.into(),
			cheap_model: String::new(),
			payload_cap_mb: None,
			subagent_model: None,
			has_api_key: key,
		}
	}

	fn models() -> CoderModels {
		CoderModels {
			providers: vec![
				provider("old", "ChatGPT", ProviderKind::ChatGpt, "gpt-6-astra", false),
				provider("c1", "Claude", ProviderKind::ClaudeCode, "opus", false),
				provider(
					"gpt",
					"ChatGPT subscription",
					ProviderKind::ChatGpt,
					"gpt-6-astra",
					true,
				),
				provider("c2", "Claude subscription", ProviderKind::ClaudeCode, "opus", false),
				provider("gw", "Gateway", ProviderKind::Custom, "alibaba/qwen4", true),
			],
			..CoderModels::default()
		}
	}

	fn found(models: &CoderModels, wanted: &str) -> (String, String) {
		let model = models.find_offered(wanted).unwrap();
		(model.pick.provider.unwrap_or_default(), model.pick.model)
	}

	#[test]
	fn a_model_is_found_by_the_name_a_person_uses() {
		let models = models();
		let astra = ("gpt".to_owned(), "gpt-6-astra".to_owned());
		for name in [
			"gpt-6-astra",
			"Astra",
			"GPT 6 Astra",
			"gpt-6-astra (ChatGPT subscription)",
		] {
			assert_eq!(found(&models, name), astra, "{name}");
		}
		assert_eq!(found(&models, "Claude Opus"), ("c1".into(), "opus".into()));
		assert_eq!(found(&models, "qwen4"), ("gw".into(), "alibaba/qwen4".into()));
	}

	#[test]
	fn only_what_can_answer_is_offered_and_claude_once() {
		let offered: Vec<String> = models().offered().iter().map(|m| m.pick.model.clone()).collect();
		assert_eq!(
			offered,
			["fable", "opus", "sonnet", "haiku", "gpt-6-astra", "alibaba/qwen4"]
		);
	}

	#[test]
	fn the_list_that_ships_stands_in_for_one_the_user_has_not_made() {
		let mut models = models();
		models.shipped = crate::shipped_models::tests::defaults();
		let offered = |models: &CoderModels| -> Vec<String> {
			let offered = models.offered().into_iter();
			offered.map(|model| model.pick.model).collect()
		};
		assert_eq!(offered(&models), ["opus", "gpt-6-astra", "alibaba/qwen4"]);
		models.model_list = Arc::new(vec![SubagentModelPick {
			provider: CoderProviderLock::User { id: "c1".into() },
			model: "haiku".into(),
		}]);
		assert_eq!(offered(&models), ["haiku"]);
	}

	#[test]
	fn a_worker_gets_the_model_named_before_the_one_for_its_job() {
		let mut models = models();
		let listed = |id: &str, model: &str| SubagentModelPick {
			provider: CoderProviderLock::User { id: id.into() },
			model: model.into(),
		};
		models.job_models = vec![moon_protocol::coder_models::JobModels {
			job: ModelJob::Coding,
			models: vec![listed("c1", "sonnet"), listed("gpt", "gpt-6-astra")],
		}];
		let chosen = |wanted, job| models.for_worker(wanted, job).unwrap().map(|pick| pick.model);
		assert_eq!(chosen(None, Some(ModelJob::Coding)).as_deref(), Some("sonnet"));
		assert_eq!(
			chosen(Some("astra"), Some(ModelJob::Coding)).as_deref(),
			Some("gpt-6-astra")
		);
		assert_eq!(chosen(Some(" "), Some(ModelJob::Coding)).as_deref(), Some("sonnet"));
		assert_eq!(chosen(None, Some(ModelJob::Images)), None);
		assert_eq!(chosen(None, None), None);
		assert!(models.for_worker(Some("no such"), Some(ModelJob::Coding)).is_err());
	}

	#[test]
	fn the_users_own_list_is_all_there_is() {
		let mut models = models();
		let listed = |id: &str, model: &str| SubagentModelPick {
			provider: CoderProviderLock::User { id: id.into() },
			model: model.into(),
		};
		models.model_list = Arc::new(vec![
			listed("gpt", "gpt-6-sol"),
			listed("gpt", "gpt-6-luna"),
			listed("gone", "x"),
		]);
		assert_eq!(found(&models, "sol").1, "gpt-6-sol");
		let unknown = models.find_offered("opus").unwrap_err();
		assert!(unknown.contains("not an available model") && unknown.contains("gpt-6-sol (ChatGPT subscription)"));
		assert!(models.find_offered("gpt-6").unwrap_err().contains("more than one"));
		assert!(models.find_offered("").is_err());
	}
}
