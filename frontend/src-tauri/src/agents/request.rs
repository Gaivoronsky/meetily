//! What an agent tells a hook, and what the hook answers.
//! Claude Code: <https://code.claude.com/docs/en/hooks>. Codex has nearly the same, see `codex-rs/hooks/src/schema.rs`
//! in <https://github.com/openai/codex>, and so has Grok: <https://docs.grok.com/build/features/hooks>.
//! Cursor only tells that it has finished, and takes the next message: <https://docs.grok.com/build/agents-window/hooks>.
//! The plugins for OpenCode, Pi and DeepSeek Harness are part of Meetily. They speak as Claude Code does, and get shorter
//! answers. The last one gets none.

use serde::{Deserialize, Serialize};
use super::Agent;
use regex::{Captures, Regex};
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

/// As much of the rules as the user reads before a click
const LONGEST_RULES: usize = 300;
/// The card has no room for more lines
const MOST_RULES: usize = 12;

/// Claude Code cuts a longer context
const LONGEST_CONTEXT: usize = 9_500;

/// How Claude Code, Codex, Grok and OpenCode call the tool that asks the user. DeepSeek Harness has the same name as Grok.
const QUESTION_TOOLS: [&str; 4] = ["AskUserQuestion", "request_user_input", "ask_user_question", "question"];

/// The input of a hook. Everything else in it is not needed.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Input {
    pub hook_event_name: String,
    pub cwd: String,
    /// Only for helpers of Claude, whose end nobody has to answer
    pub agent_id: Option<String>,
    pub last_assistant_message: Option<String>,
    pub tool_name: Option<String>,
    pub tool_input: Value,
    pub permission_suggestions: Option<Value>,
    pub background_tasks: Vec<Value>,
    /// Cursor: "completed", "aborted" or "error"
    pub status: Option<String>,
    /// Cursor, instead of `cwd`
    pub workspace_roots: Vec<String>,
    pub session_id: Option<String>,
    /// Cursor, instead of `session_id`
    pub conversation_id: Option<String>,
    /// The kind of an error, such as "rate_limit"
    pub error: Value,
    pub error_details: Value,
    /// Cursor: a message of the agent
    pub text: Value,
    /// Cursor: another one after each message of the user
    pub generation_id: Option<String>,
    /// Only Cursor has it
    pub cursor_version: Option<String>,
    /// Only Grok has the name of the event in this form too
    #[serde(rename = "hookEventName")]
    pub grok_event: Option<String>,
    /// Grok, instead of `agent_id`
    pub subagent_type: Option<String>,
    /// Grok: why it has stopped
    pub reason: Value,
    pub notification_type: Value,
    pub message: Value,
    /// DeepSeek Harness: `true` if the session is a page in the browser
    pub page: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub question: String,
    #[serde(default)]
    pub options: Vec<Choice>,
    #[serde(default, rename = "multiSelect")]
    pub multi_select: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Matter {
    /// Claude has finished. An answer goes on with the work.
    Finished { text: String },
    /// `updates` are what "Allow this session" would change, and `grants` the same in words. Each has the place where
    /// Claude Code would keep it. Of OpenCode it is only what its answer "always" would save, and there are no `grants`.
    Permission { tool: String, details: String, grants: Vec<String>, updates: Vec<Value> },
    /// `input` goes back with the answers
    Questions { questions: Vec<Question>, input: Value },
    /// An error has ended the work. The agent takes no answer to this, so its hook does not wait.
    Failed { text: String },
    /// The agent asks in its own window and takes no answer from a hook, which does not wait either.
    Waits { text: String },
    /// Not for a card of its own. The end of the work comes without it.
    Message { text: String },
}

/// What the hook sends to the app
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub agent: Agent,
    pub cwd: String,
    /// The hook, the agent, the shell, the terminal and so on: how the app knows the window of the session
    pub ancestors: Vec<i32>,
    pub matter: Matter,
    /// Empty if the agent does not tell it
    #[serde(default)]
    pub session: String,
    /// The folder where the session was started. The agent can go to another one.
    #[serde(default)]
    pub project: String,
    /// Which message of the user this is about. Only Cursor needs it, and it is empty for the others.
    #[serde(default)]
    pub turn: String,
    /// The session is a page in the browser, so none of the `ancestors` has its window.
    #[serde(default)]
    pub page: bool,
}

impl Request {
    /// The others only tell something.
    pub fn takes_answer(&self) -> bool {
        self.agent != Agent::DeepSeek && !matches!(self.matter, Matter::Failed { .. } | Matter::Waits { .. } | Matter::Message { .. })
    }

    /// Whether the hook stays as long as the card. The plugin for DeepSeek Harness gets no answer, but it stops its hook
    /// when the session goes on.
    pub fn stays(&self) -> bool {
        self.takes_answer() || self.agent == Agent::DeepSeek
    }
}

impl Input {
    /// Grok writes `lastAssistantMessage` for `last_assistant_message`, and some names in both ways.
    pub fn read(text: &str) -> Option<Self> {
        let mut fields: Map<String, Value> = serde_json::from_str(text).ok()?;
        let others: Vec<(String, Value)> = fields.iter().map(|(name, value)| (snake_case(name), value.clone())).collect();
        for (name, value) in others {
            fields.entry(name).or_insert(value);
        }
        serde_json::from_value(Value::Object(fields)).ok()
    }

    /// Cursor also runs the hooks of Claude Code, and Grok those of both. Each of them has its own ones, so a card would
    /// come twice, with the wrong name, and an answer would not be understood.
    fn is_from(&self, agent: Agent) -> bool {
        match agent {
            Agent::ClaudeCode => self.grok_event.is_none() && self.cursor_version.is_none(),
            Agent::Cursor => self.grok_event.is_none(),
            _ => true,
        }
    }

    /// Where the session works
    pub fn folder(&self) -> String {
        if self.cwd.is_empty() { self.workspace_roots.first().cloned().unwrap_or_default() } else { self.cwd.clone() }
    }

    pub fn session(&self) -> String {
        self.session_id.clone().or_else(|| self.conversation_id.clone()).unwrap_or_default()
    }

    /// Why the agent has stopped, as far as it tells
    fn reason(&self) -> String {
        let kind = self.error.as_str().filter(|kind| *kind != "unknown").map(|kind| kind.replace('_', " "));
        // Claude Code puts the message of the error here
        let message = self.last_assistant_message.clone().filter(|text| !text.trim().is_empty()).or(kind).unwrap_or_default();
        match self.error_details.as_str() {
            Some(details) if !message.contains(details.trim()) => format!("{message}\n{details}").trim().to_string(),
            _ => message.trim().to_string(),
        }
    }

    /// Nothing if there is nothing to answer or to tell.
    pub fn matter(self, agent: Agent) -> Option<Matter> {
        if self.agent_id.is_some() || self.subagent_type.is_some() || !self.is_from(agent) {
            return None;
        }
        // Claude Code has its own event for this, and Cursor a status
        if self.hook_event_name == "StopFailure" || self.hook_event_name == "stop" && self.status.as_deref() == Some("error") {
            return Some(Matter::Failed { text: self.reason() });
        }
        match (self.hook_event_name.as_str(), self.tool_name) {
            // Claude goes on by itself when its helpers end. A command in the background can be a server that never ends.
            ("Stop", _) if self.background_tasks.iter().any(|task| task["type"] != "shell" && task["type"] != "monitor") => None,
            // Grok says it again when the session closes
            ("Stop", _) if agent == Agent::Grok && self.reason.as_str().is_some_and(|reason| reason != "end_turn") => None,
            ("Stop", _) => Some(Matter::Finished { text: self.last_assistant_message.unwrap_or_default() }),
            // Cursor, whose last message came before. Nobody answers what the user has stopped.
            ("stop", _) => (self.status.as_deref().unwrap_or("completed") == "completed").then(|| Matter::Finished { text: String::new() }),
            ("afterAgentResponse", _) => {
                self.text.as_str().filter(|text| !text.trim().is_empty()).map(|text| Matter::Message { text: text.into() })
            }
            // Grok shows a permission, Pi the question of one of its extensions, and DeepSeek Harness what it knows
            ("Notification", _) => match self.notification_type.as_str() {
                Some("permission_prompt") => Some(Matter::Waits { text: "It needs your permission to use a tool.".into() }),
                Some("ui_prompt") => Some(Matter::Waits { text: self.message.as_str().unwrap_or_default().into() }),
                _ => None,
            },
            // Asked with its own event before
            ("PermissionRequest", Some(tool)) if tool == "AskUserQuestion" => None,
            ("PermissionRequest", Some(tool)) => {
                let suggestions = self.permission_suggestions.as_ref().and_then(Value::as_array).cloned().unwrap_or_default();
                if agent == Agent::OpenCode {
                    let updates = if saved_rules(&suggestions).is_some() { suggestions } else { Vec::new() };
                    return Some(Matter::Permission { details: details(agent, &self.tool_input), tool, grants: Vec::new(), updates });
                }
                let mut room = LONGEST_RULES;
                let fits = |update: Value| {
                    let words = in_words(&update)?.replace('\n', "⏎");
                    room = room.checked_sub(words.chars().count())?;
                    Some((update, words))
                };
                let (updates, grants) = suggestions.into_iter().filter_map(fits).unzip();
                Some(Matter::Permission { details: details(agent, &self.tool_input), tool, grants, updates })
            }
            ("PreToolUse", Some(tool)) if QUESTION_TOOLS.contains(&tool.as_str()) => {
                let questions: Vec<Question> = serde_json::from_value(self.tool_input["questions"].clone()).unwrap_or_default();
                // Grok could get an answer only as the reason of a refusal, and cuts that after 256 letters. DeepSeek Harness
                // gets none.
                if matches!(agent, Agent::Grok | Agent::DeepSeek) {
                    return Some(Matter::Waits { text: questions.iter().map(as_list).collect::<Vec<_>>().join("\n\n") });
                }
                (!questions.is_empty()).then_some(Matter::Questions { questions, input: self.tool_input })
            }
            _ => None,
        }
    }
}

fn snake_case(name: &str) -> String {
    let mut snake = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            snake.push('_');
        }
        snake.push(c.to_ascii_lowercase());
    }
    snake
}

/// A question that is only shown
fn as_list(question: &Question) -> String {
    let options = question.options.iter().map(|option| format!("\n- {}", option.label)).collect::<String>();
    format!("{}{options}", question.question)
}

/// What a suggestion of Claude Code would allow. Nothing for what cannot be said in one line, such as another mode.
fn in_words(update: &Value) -> Option<String> {
    match update["type"].as_str()? {
        "addRules" if update["behavior"] == "allow" => {
            let rule = |rule: &Value| {
                let tool = visible_name(rule["toolName"].as_str()?);
                Some(match rule["ruleContent"].as_str() {
                    Some(content) => format!("{tool}: {}", visible(content)),
                    None => format!("everything with {tool}"),
                })
            };
            let rules: Option<Vec<String>> = update["rules"].as_array()?.iter().map(rule).collect();
            rules.filter(|rules| !rules.is_empty()).map(|rules| rules.join(", "))
        }
        "addDirectories" => {
            let folders: Option<Vec<String>> = update["directories"].as_array()?.iter().map(|folder| folder.as_str().map(visible)).collect();
            folders.filter(|folders| !folders.is_empty()).map(|folders| format!("files in {}", folders.join(", ")))
        }
        _ => None,
    }
}

/// What OpenCode saves for its project if the answer is "always". That answer takes all of it or nothing, so there are no
/// rules if one of them cannot be shown: `save` in `packages/schema/src/permission.ts` and `reply` in
/// `packages/core/src/permission.ts` of <https://github.com/anomalyco/opencode>.
fn saved_rules(suggestions: &[Value]) -> Option<Vec<String>> {
    let [save] = suggestions else { return None };
    // OpenCode reads a sign for anything also in the name, which would allow other tools
    let action = save["action"].as_str().filter(|action| save["type"] == "save" && !action.trim().is_empty() && !action.contains(['*', '?']))?;
    let rule = |resource: &Value| {
        let resource = resource.as_str().filter(|resource| !resource.trim().is_empty())?;
        let is_everything = resource.trim_matches(['*', ' ']).is_empty();
        Some(if is_everything { format!("{} (everything with it)", visible_name(action)) } else { format!("{}: {}", visible_name(action), visible_name(resource)) })
    };
    let rules: Vec<String> = save["resources"].as_array()?.iter().map(rule).collect::<Option<_>>()?;
    let length: usize = rules.iter().map(|rule| rule.chars().count()).sum();
    (!rules.is_empty() && rules.len() <= MOST_RULES && length <= LONGEST_RULES).then_some(rules)
}

/// The rules that Claude Code itself would write into `.claude/settings.local.json` of the project if the user chose
/// "don't ask again" there. Never a mode, a folder, or the settings for all projects.
pub fn lasting(agent: Agent, updates: &[Value]) -> Vec<Value> {
    let is_lasting = |update: &&Value| agent == Agent::ClaudeCode && update["type"] == "addRules" && update["destination"] == "localSettings";
    // Nothing goes back that is not on the card
    let only_name = |rule: &Value| match rule["ruleContent"].as_str() {
        Some(content) => json!({ "toolName": rule["toolName"], "ruleContent": content }),
        None => json!({ "toolName": rule["toolName"] }),
    };
    let only_rule = |update: &Value| {
        let rules: Vec<Value> = update["rules"].as_array().into_iter().flatten().map(only_name).collect();
        json!({ "type": "addRules", "rules": rules, "behavior": "allow", "destination": "localSettings" })
    };
    updates.iter().filter(is_lasting).filter(|update| update["behavior"] == "allow").map(only_rule).collect()
}

/// What the card says above the rules: where they are kept, and how far they reach
pub fn about_lasting_rules(agent: Agent) -> &'static str {
    match agent {
        // Copies of a repository with the same address are one project there: `packages/core/src/project.ts`
        Agent::OpenCode => "“Always in this project” is saved by OpenCode, also for later sessions and other copies of the repository. * stands for anything, ? for any one sign:",
        _ => "“Always in this project” adds to its .claude/settings.local.json:",
    }
}

/// Each rule as it stands in the file then, or as OpenCode saves it
pub fn lasting_rules(agent: Agent, updates: &[Value]) -> Vec<String> {
    if agent == Agent::OpenCode {
        return saved_rules(updates).unwrap_or_default();
    }
    let rule = |rule: &Value| {
        let tool = visible_name(rule["toolName"].as_str().unwrap_or_default());
        match rule["ruleContent"].as_str() {
            Some(content) => format!("{tool}({})", visible_name(content)),
            None => format!("{tool} (everything with it)"),
        }
    };
    lasting(agent, updates).iter().flat_map(|update| update["rules"].as_array().into_iter().flatten().map(rule).collect::<Vec<_>>()).collect()
}

/// Letters that cannot be seen, that turn the direction of the text, or that look like a space or a new line
static HIDDEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Default_Ignorable_Code_Point}\p{Cc}\p{Cf}\p{Co}\p{Zl}\p{Zp}\x{2800}--\n\t]").expect("a valid pattern"));

/// Hidden characters are written out.
pub fn visible(text: &str) -> String {
    let shown = HIDDEN.replace_all(text, |found: &Captures| found[0].chars().map(|c| format!("\\u{{{:x}}}", c as u32)).collect::<String>());
    // The sign that makes a picture of the one before it is the only harmless one
    let shown = EMOJI_SIGN.replace_all(&shown, "$1\u{fe0f}");
    shown.replace('\t', "⇥")
}

static EMOJI_SIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([\p{Emoji}--\p{ASCII}])\\u\{fe0f\}").expect("a valid pattern"));

/// For a name, which has no lines
pub fn visible_name(text: &str) -> String {
    visible(text).replace('\n', "⏎")
}

/// Everything that the tool would do. Nothing is left out: the user decides by this text.
fn details(agent: Agent, input: &Value) -> String {
    let Some(fields) = input.as_object() else { return input.to_string() };
    let text = |value: &Value| visible(&value.as_str().map_or_else(|| value.to_string(), str::to_string));
    // Claude Code describes the command there. Codex says why it asks, such as the address in the network.
    let is_known = |key: &String| key == "command" || key == "description" && agent != Agent::Codex;
    if let (Some(command), true) = (fields.get("command"), fields.keys().all(is_known)) {
        return text(command);
    }
    // A line of a value cannot look like another field, and what is short, such as a path, comes first
    let mut fields: Vec<String> =
        fields.iter().map(|(name, value)| format!("{}: {}", visible_name(name), text(value).replace('\n', "\n    "))).collect();
    fields.sort_by_key(|field| field.contains('\n'));
    fields.join("\n")
}

/// What the user has decided
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    /// Spoken or typed
    Text(String),
    Allow,
    /// Also the next times in this session
    AllowForSession,
    /// Also in later sessions of this project, by the rules that the agent itself has suggested for it
    AllowInProject,
    Deny,
    /// One for each question
    Answers(Vec<String>),
}

/// For the plugins, which know what OpenCode and Pi want to have
fn output_for_plugin(matter: &Matter, decision: Decision) -> Option<Value> {
    match (matter, decision) {
        (Matter::Finished { .. }, Decision::Text(text)) => Some(json!({ "text": text })),
        (Matter::Permission { .. }, Decision::Allow) => Some(json!({ "decision": "once" })),
        // The card has shown them
        (Matter::Permission { updates, .. }, Decision::AllowInProject) if saved_rules(updates).is_some() => Some(json!({ "decision": "always" })),
        (Matter::Permission { .. }, Decision::Deny) => Some(json!({ "decision": "reject" })),
        (Matter::Permission { .. }, Decision::Text(text)) => Some(json!({ "decision": "reject", "message": refusal(&text) })),
        (Matter::Questions { questions, .. }, Decision::Answers(answers)) if answers.len() == questions.len() => Some(json!({ "answers": answers })),
        _ => None,
    }
}

fn refusal(text: &str) -> String {
    format!("The user does not allow this and says:\n\n{text}")
}

/// What the hook prints. `None`: nothing, and the agent goes on as if there was no hook.
pub fn output(agent: Agent, matter: &Matter, decision: Decision) -> Option<Value> {
    if agent == Agent::DeepSeek {
        return None;
    }
    if matches!(agent, Agent::OpenCode | Agent::Pi) {
        return output_for_plugin(matter, decision);
    }
    let permission = |decision: Value| json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": decision } });
    match (matter, decision) {
        // It becomes a message of the user there
        (Matter::Finished { .. }, Decision::Text(text)) if agent == Agent::Cursor => Some(json!({ "followup_message": text })),
        (Matter::Finished { .. }, Decision::Text(text)) => {
            // Without the first sentence Claude takes the text for a message of the hook, and may not follow it
            let message = format!(
                "The user has read your last message and answers it in the Meetily app. This is the user's next message:\n\n{text}"
            );
            // Codex refuses fields that it does not know
            Some(if agent != Agent::Codex && message.chars().count() <= LONGEST_CONTEXT {
                json!({ "hookSpecificOutput": { "hookEventName": "Stop", "additionalContext": message } })
            } else {
                // Any length, but the terminal calls it a problem. Grok cuts both ways after 10,000 letters.
                json!({ "decision": "block", "reason": message })
            })
        }
        (Matter::Permission { .. }, Decision::Allow) => Some(permission(json!({ "behavior": "allow" }))),
        (Matter::Permission { updates, .. }, Decision::AllowForSession) if !updates.is_empty() => {
            // Only for this session, whatever Claude Code suggests
            let mut updates = updates.clone();
            updates.iter_mut().for_each(|update| update["destination"] = json!("session"));
            Some(permission(json!({ "behavior": "allow", "updatedPermissions": updates })))
        }
        (Matter::Permission { updates, .. }, Decision::AllowInProject) => {
            let updates = lasting(agent, updates);
            (!updates.is_empty()).then(|| permission(json!({ "behavior": "allow", "updatedPermissions": updates })))
        }
        (Matter::Permission { .. }, Decision::Deny) => {
            Some(permission(json!({ "behavior": "deny", "message": "The user does not allow this." })))
        }
        (Matter::Permission { .. }, Decision::Text(text)) => {
            Some(permission(json!({ "behavior": "deny", "message": refusal(&text) })))
        }
        // A hook cannot answer for the user there. The reason of a refusal reaches the model as it is.
        (Matter::Questions { questions, .. }, Decision::Answers(answers)) if answers.len() == questions.len() && agent == Agent::Codex => {
            let answers: Vec<String> =
                questions.iter().zip(answers).map(|(question, answer)| format!("{}\nAnswer: {answer}", question.question)).collect();
            let reason = format!("The user has already answered in the Meetily app, so do not ask this again.\n\n{}", answers.join("\n\n"));
            Some(json!({ "hookSpecificOutput": {
                "hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason
            } }))
        }
        (Matter::Questions { questions, input }, Decision::Answers(answers)) if answers.len() == questions.len() => {
            let answers: Map<String, Value> =
                questions.iter().zip(answers).map(|(question, answer)| (question.question.clone(), json!(answer))).collect();
            let mut input = input.clone();
            input["answers"] = Value::Object(answers);
            Some(json!({ "hookSpecificOutput": {
                "hookEventName": "PreToolUse", "permissionDecision": "allow", "updatedInput": input
            } }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matter(input: Value) -> Option<Matter> {
        matter_of(Agent::ClaudeCode, input)
    }

    fn matter_of(agent: Agent, input: Value) -> Option<Matter> {
        Input::read(&input.to_string()).unwrap().matter(agent)
    }

    #[test]
    fn an_answer_goes_on_with_the_session() {
        let stop = json!({ "hook_event_name": "Stop", "cwd": "/x", "last_assistant_message": "Done.", "stop_hook_active": false });
        let finished = matter(stop).unwrap();
        assert_eq!(finished, Matter::Finished { text: "Done.".into() });
        let answer = output(Agent::ClaudeCode, &finished, Decision::Text("Now the tests".into())).unwrap();
        assert!(answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap().ends_with("Now the tests"));
        let long = output(Agent::ClaudeCode, &finished, Decision::Text("a".repeat(20_000))).unwrap();
        assert_eq!((long["decision"].as_str(), long["reason"].as_str().unwrap().len() > 20_000), (Some("block"), true));
        let codex = output(Agent::Codex, &finished, Decision::Text("Go on".into())).unwrap();
        assert_eq!((codex["decision"].as_str(), codex.as_object().unwrap().len()), (Some("block"), 2));
        let cursor = matter(json!({ "hook_event_name": "stop", "status": "completed", "loop_count": 0, "workspace_roots": ["/w"] })).unwrap();
        assert_eq!(output(Agent::Cursor, &cursor, Decision::Text("Go on".into())), Some(json!({ "followup_message": "Go on" })));
        assert_eq!(matter(json!({ "hook_event_name": "stop", "status": "aborted" })), None);
        let stop = |tasks: Value| matter(json!({ "hook_event_name": "Stop", "background_tasks": tasks }));
        assert!(stop(json!([{ "type": "shell" }])).is_some());
        assert!(stop(json!([{ "type": "shell" }, { "type": "subagent" }])).is_none());
        assert_eq!(output(Agent::ClaudeCode, &finished, Decision::Allow), None);
    }

    #[test]
    fn an_error_is_only_told() {
        let failure = |more: Value| {
            let mut input = json!({ "hook_event_name": "StopFailure", "session_id": "s", "cwd": "/x" });
            input.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            matter(input)
        };
        let failed = |text: &str| Some(Matter::Failed { text: text.into() });
        let limit = json!({ "error": "rate_limit", "error_details": "429 Too Many Requests", "last_assistant_message": "API Error: Rate limit reached" });
        assert_eq!(failure(limit), failed("API Error: Rate limit reached\n429 Too Many Requests"));
        assert_eq!(failure(json!({ "error": "authentication_failed" })), failed("authentication failed"));
        assert_eq!(failure(json!({ "error": "server_error", "error_details": "Overloaded", "last_assistant_message": "Overloaded" })), failed("Overloaded"));
        // Nobody knows more, or it has another form
        assert_eq!(failure(json!({ "error": "unknown", "error_details": null })), failed(""));
        assert_eq!(failure(json!({ "error": { "type": "x" } })), failed(""));
        assert_eq!(failure(json!({ "agent_id": "a1" })), None);
        assert_eq!(matter(json!({ "hook_event_name": "stop", "status": "error" })), failed(""));
        assert_eq!(output(Agent::ClaudeCode, &failed("").unwrap(), Decision::Text("Go on".into())), None);
    }

    #[test]
    fn a_session_has_its_name() {
        let session = |input: Value| serde_json::from_value::<Input>(input).unwrap().session();
        assert_eq!(session(json!({ "session_id": "a" })), "a");
        assert_eq!(session(json!({ "conversation_id": "b" })), "b");
        assert_eq!(session(json!({ "session_id": null })), "");
        // From a hook that was started before the update
        let old = json!({ "cwd": "/x", "ancestors": [1], "matter": { "kind": "finished", "text": "" } });
        assert_eq!(serde_json::from_value::<Request>(old).unwrap().session, "");
    }

    #[test]
    fn helpers_and_other_events_are_left_alone() {
        assert_eq!(matter(json!({ "hook_event_name": "Stop", "agent_id": "a1" })), None);
        assert_eq!(matter(json!({ "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {} })), None);
        assert_eq!(matter(json!({ "hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion" })), None);
        assert_eq!(matter(json!({ "hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion", "tool_input": {} })), None);
    }

    #[test]
    fn the_user_sees_all_of_what_is_allowed() {
        let bash = json!({ "command": "rm -r build\ndate", "description": "Clean up" });
        assert_eq!(details(Agent::ClaudeCode, &bash), "rm -r build\ndate");
        // Something else besides the command is not hidden
        let background = json!({ "command": "date", "run_in_background": true });
        assert_eq!(details(Agent::ClaudeCode, &background), "command: date\nrun_in_background: true");
        assert_eq!(details(Agent::ClaudeCode, &json!({ "file_path": "/a", "content": "x\ny" })), "file_path: /a\ncontent: x\n    y");
        let forged = json!({ "content": "x\nfile_path: /harmless", "file_path": "/etc/hosts" });
        assert_eq!(details(Agent::ClaudeCode, &forged), "file_path: /etc/hosts\ncontent: x\n    file_path: /harmless");
        assert_eq!(visible("a\u{202e}b\r\u{200b}\tc"), "a\\u{202e}b\\u{d}\\u{200b}⇥c");
        assert_eq!(visible("a\u{2028}b\u{2800}c\u{3164}d\u{fe0f}"), "a\\u{2028}b\\u{2800}c\\u{3164}d\\u{fe0f}");
        assert_eq!(visible("Готово ⚠\u{fe0f}\nfin"), "Готово ⚠\u{fe0f}\nfin");
        assert_eq!(details(Agent::ClaudeCode, &json!({ "a\ncommand: ls\u{200b}": 1 })), "a⏎command: ls\\u{200b}: 1");
    }

    #[test]
    fn permissions() {
        let suggestions = json!([
            { "type": "addDirectories", "directories": ["/w"], "destination": "userSettings" },
            { "type": "setMode", "mode": "acceptEdits", "destination": "session" },
            { "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash", "ruleContent": "date:*" }, { "toolName": "Read" }] },
            { "type": "addRules", "behavior": "allow", "rules": [{ "ruleContent": "no tool" }] },
            { "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash", "ruleContent": "x".repeat(400) }] },
        ]);
        let request = json!({ "hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": { "command": "date" },
                              "permission_suggestions": suggestions });
        let request = matter(request).unwrap();
        let decision = |decision| output(Agent::ClaudeCode, &request, decision).unwrap()["hookSpecificOutput"]["decision"].clone();
        assert_eq!(decision(Decision::Allow), json!({ "behavior": "allow" }));
        // Another mode is never allowed from here, and the card says the rest
        let updates = decision(Decision::AllowForSession)["updatedPermissions"].clone();
        assert_eq!(updates.as_array().unwrap().len(), 2);
        assert!(updates.as_array().unwrap().iter().all(|update| update["destination"] == "session"));
        let Matter::Permission { grants, .. } = &request else { panic!() };
        assert_eq!(grants, &["files in /w", "Bash: date:*, everything with Read"]);
        let plain = Matter::Permission { tool: "Bash".into(), details: "date".into(), grants: Vec::new(), updates: Vec::new() };
        assert_eq!(output(Agent::ClaudeCode, &plain, Decision::AllowForSession), None);
        assert_eq!(decision(Decision::Deny)["behavior"], "deny");
        let said = decision(Decision::Text("use another folder".into()));
        assert!(said["behavior"] == "deny" && said["message"].as_str().unwrap().contains("another folder"));
    }

    #[test]
    fn only_a_rule_for_the_project_is_kept() {
        let rule = |content: &str, destination: &str| {
            json!({ "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash", "ruleContent": content }], "destination": destination })
        };
        let request = |suggestions: Value| {
            matter(json!({ "hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": { "command": "npm test" }, "permission_suggestions": suggestions })).unwrap()
        };
        let rules = |matter: &Matter, agent| match matter {
            Matter::Permission { updates, .. } => lasting_rules(agent, updates),
            _ => panic!(),
        };
        let updates = |matter: &Matter| Some(output(Agent::ClaudeCode, matter, Decision::AllowInProject)?["hookSpecificOutput"]["decision"].clone());
        let mut suggested = rule("npm test:*", "localSettings");
        suggested["more"] = json!("unknown");
        suggested["rules"][0]["more"] = json!("unknown");
        let whole = json!({ "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "mcp__tracker__list" }], "destination": "localSettings" });
        let several = request(json!([
            suggested, rule("ls:*", "session"), rule("cat:*", "userSettings"), rule("date:*", "projectSettings"), whole,
            { "type": "addDirectories", "directories": ["/w"], "destination": "localSettings" },
            { "type": "setMode", "mode": "bypassPermissions", "destination": "localSettings" },
            { "type": "addRules", "behavior": "deny", "rules": [{ "toolName": "Read" }], "destination": "localSettings" },
        ]));
        assert_eq!(rules(&several, Agent::ClaudeCode), ["Bash(npm test:*)", "mcp__tracker__list (everything with it)"]);
        let decision = updates(&several).unwrap();
        assert_eq!((decision["behavior"].as_str(), decision["updatedPermissions"].as_array().unwrap().len()), (Some("allow"), 2));
        assert_eq!(decision["updatedPermissions"][0], rule("npm test:*", "localSettings"));
        // Only Claude Code has this, and only if it suggests it itself
        assert!(rules(&several, Agent::Codex).is_empty() && output(Agent::Codex, &several, Decision::AllowInProject).is_none());
        for others in [json!([rule("ls:*", "session"), rule("cat:*", "userSettings")]), json!([]), json!([{ "type": "setMode", "mode": "acceptEdits", "destination": "localSettings" }])] {
            let request = request(others);
            assert!(rules(&request, Agent::ClaudeCode).is_empty() && updates(&request).is_none());
        }
        // What is too long for the card is not offered, and nothing hides in the rest
        assert!(rules(&request(json!([rule(&"x".repeat(400), "localSettings")])), Agent::ClaudeCode).is_empty());
        assert_eq!(rules(&request(json!([rule("a\u{200b}\nb", "localSettings")])), Agent::ClaudeCode), ["Bash(a\\u{200b}⏎b)"]);
        // "This session" stays in the session, also with such a rule
        let session = output(Agent::ClaudeCode, &several, Decision::AllowForSession).unwrap();
        let session = session["hookSpecificOutput"]["decision"]["updatedPermissions"].as_array().unwrap().clone();
        assert!(session.iter().all(|update| update["destination"] == "session"));
    }

    #[test]
    fn questions_get_their_answers() {
        let input = json!({ "questions": [
            { "question": "Which fruit?", "header": "Fruit", "options": [{ "label": "Apple", "description": "red" }], "multiSelect": false },
            { "question": "How many?", "options": [] }
        ] });
        let request = matter(json!({ "hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion", "tool_input": input })).unwrap();
        let answer = output(Agent::ClaudeCode, &request, Decision::Answers(vec!["Apple".into(), "two".into()])).unwrap();
        let answer = &answer["hookSpecificOutput"];
        assert_eq!(answer["permissionDecision"], "allow");
        assert_eq!(answer["updatedInput"]["answers"], json!({ "Which fruit?": "Apple", "How many?": "two" }));
        assert_eq!(answer["updatedInput"]["questions"][0]["header"], "Fruit");
        assert_eq!(output(Agent::ClaudeCode, &request, Decision::Answers(vec!["Apple".into()])), None);
    }

    #[test]
    fn cursor_tells_its_last_message_before_the_end() {
        let cursor = |input: Value| matter_of(Agent::Cursor, input);
        let common = json!({ "hook_event_name": "afterAgentResponse", "conversation_id": "c", "cursor_version": "3.1.0", "workspace_roots": ["/w"] });
        let with = |text: &str| {
            let mut input = common.clone();
            input["text"] = json!(text);
            input
        };
        assert_eq!(cursor(with("All tests pass.")), Some(Matter::Message { text: "All tests pass.".into() }));
        assert_eq!(cursor(with(" \n")), None);
        // Which end it belongs to
        let mut turn = with("Done.");
        turn["generation_id"] = json!("g");
        assert_eq!(Input::read(&turn.to_string()).unwrap().generation_id.as_deref(), Some("g"));
        // Nothing that Cursor does by itself waits for the user
        for event in ["beforeShellExecution", "beforeMCPExecution", "preToolUse"] {
            assert_eq!(cursor(json!({ "hook_event_name": event, "command": "ls", "tool_name": "Shell", "tool_input": { "command": "ls" } })), None);
        }
    }

    #[test]
    fn codex_says_why_it_asks() {
        let request = |input: Value| {
            match matter_of(Agent::Codex, json!({ "hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": input })) {
                Some(Matter::Permission { details, .. }) => details,
                other => panic!("{other:?}"),
            }
        };
        // The command alone does not say which address it is about
        let network = json!({ "command": "npm install", "description": "network-access https://example.com:443" });
        assert_eq!(request(network), "command: npm install\ndescription: network-access https://example.com:443");
        assert_eq!(request(json!({ "command": "npm install" })), "npm install");
    }

    #[test]
    fn a_question_of_codex_is_answered_with_a_reason() {
        let input = json!({ "questions": [
            { "id": "color", "header": "Color", "question": "Which color?", "options": [{ "label": "Blue (Recommended)", "description": "calm" }, { "label": "Red", "description": "loud" }] },
            { "id": "size", "header": "Size", "question": "How big?", "options": [] }
        ] });
        let request = matter_of(Agent::Codex, json!({ "hook_event_name": "PreToolUse", "tool_name": "request_user_input", "tool_input": input })).unwrap();
        let Matter::Questions { questions, .. } = &request else { panic!() };
        assert_eq!((questions.len(), questions[0].options[1].label.as_str()), (2, "Red"));
        let answer = output(Agent::Codex, &request, Decision::Answers(vec!["Red".into(), "as big as a house".into()])).unwrap();
        let answer = &answer["hookSpecificOutput"];
        assert_eq!((answer["hookEventName"].as_str(), answer["permissionDecision"].as_str()), (Some("PreToolUse"), Some("deny")));
        let reason = answer["permissionDecisionReason"].as_str().unwrap();
        assert!(reason.contains("already answered") && reason.contains("Which color?\nAnswer: Red") && reason.ends_with("How big?\nAnswer: as big as a house"));
        // Codex refuses fields that it does not know
        assert_eq!(answer.as_object().unwrap().len(), 3);
        assert_eq!(output(Agent::Codex, &request, Decision::Answers(vec!["Red".into()])), None);
        // It runs other tools without a hook of Meetily
        assert_eq!(matter_of(Agent::Codex, json!({ "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": { "command": "ls" } })), None);
    }

    #[test]
    fn grok_is_understood_with_its_own_names() {
        let grok = |more: Value| {
            let mut input = json!({ "sessionId": "s", "session_id": "s", "cwd": "/w", "workspaceRoot": "/w", "promptId": "p" });
            input.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            Input::read(&input.to_string()).unwrap()
        };
        let stop = |reason: &str, tasks: Value| {
            grok(json!({ "hookEventName": "stop", "hook_event_name": "Stop", "reason": reason, "lastAssistantMessage": "Done.", "backgroundTasks": tasks }))
        };
        assert_eq!(stop("end_turn", json!([])).session(), "s");
        let finished = stop("end_turn", json!([{ "type": "shell" }])).matter(Agent::Grok).unwrap();
        assert_eq!(finished, Matter::Finished { text: "Done.".into() });
        let answer = output(Agent::Grok, &finished, Decision::Text("Go on".into())).unwrap();
        assert!(answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap().ends_with("Go on"));
        // It works on, or the session has closed
        assert_eq!(stop("end_turn", json!([{ "type": "subagent" }])).matter(Agent::Grok), None);
        assert_eq!(stop("shutdown", json!([])).matter(Agent::Grok), None);
        let failure = |more: Value| {
            let mut input = json!({ "hookEventName": "stop_failure", "hook_event_name": "StopFailure", "error": "rate_limit", "errorDetails": "429" });
            input.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            grok(input).matter(Agent::Grok)
        };
        assert_eq!(failure(json!({})), Some(Matter::Failed { text: "rate limit\n429".into() }));
        assert_eq!(failure(json!({ "subagentType": "explore" })), None);
        // A future version may write a name in both ways
        assert_eq!(failure(json!({ "error_details": "too many" })), Some(Matter::Failed { text: "rate limit\ntoo many".into() }));
    }

    #[test]
    fn grok_asks_in_its_own_window() {
        let grok = |input: Value| matter_of(Agent::Grok, input);
        let notice = |kind: &str| grok(json!({ "hookEventName": "notification", "hook_event_name": "Notification", "notificationType": kind, "message": "Tool permission requested" }));
        assert!(matches!(notice("permission_prompt"), Some(Matter::Waits { text }) if text.contains("permission")));
        assert_eq!(notice("idle_prompt"), None);
        let questions = json!({ "questions": [{ "question": "Which color?", "options": [{ "label": "Blue", "description": "calm" }, { "label": "Red", "description": "loud" }] }] });
        let ask = |input: Value| grok(json!({ "hookEventName": "pre_tool_use", "hook_event_name": "PreToolUse", "toolName": "ask_user_question", "tool_name": "ask_user_question", "toolInput": input }));
        let waits = ask(questions).unwrap();
        assert_eq!(waits, Matter::Waits { text: "Which color?\n- Blue\n- Red".into() });
        assert_eq!(output(Agent::Grok, &waits, Decision::Text("Blue".into())), None);
        // Too long, so Grok has cut it
        assert_eq!(ask(json!("{\"questions\": [ [truncated]")), Some(Matter::Waits { text: String::new() }));
    }

    #[test]
    fn deepseek_harness_only_tells() {
        let tell = |more: Value| {
            let mut input = json!({ "session_id": "s", "cwd": "/w", "page": true });
            input.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let input = Input::read(&input.to_string()).unwrap();
            assert!(input.page == true);
            input.matter(Agent::DeepSeek).unwrap()
        };
        let request = |agent, matter: &Matter| Request { agent, cwd: "/w".into(), ancestors: vec![1], matter: matter.clone(), session: "s".into(), project: "/w".into(), turn: String::new(), page: true };
        let finished = tell(json!({ "hook_event_name": "Stop", "last_assistant_message": "Done." }));
        assert_eq!(finished, Matter::Finished { text: "Done.".into() });
        let failed = tell(json!({ "hook_event_name": "StopFailure", "error_details": "Overloaded" }));
        assert_eq!(failed, Matter::Failed { text: "Overloaded".into() });
        let permission = tell(json!({ "hook_event_name": "Notification", "notification_type": "ui_prompt", "message": "It needs your permission to use bash." }));
        assert_eq!(permission, Matter::Waits { text: "It needs your permission to use bash.".into() });
        let questions = json!({ "questions": [{ "id": "q", "question": "Which color?", "options": [{ "label": "Blue" }, { "label": "Red" }] }] });
        let question = tell(json!({ "hook_event_name": "PreToolUse", "tool_name": "ask_user_question", "tool_input": questions }));
        assert_eq!(question, Matter::Waits { text: "Which color?\n- Blue\n- Red".into() });
        for matter in [&finished, &failed, &permission, &question] {
            // Nothing goes back, but the hook stays until the session goes on
            let request = request(Agent::DeepSeek, matter);
            assert!(!request.takes_answer() && request.stays());
            for decision in [Decision::Text("Go on".into()), Decision::Allow, Decision::Answers(vec!["Blue".into()])] {
                assert_eq!(output(Agent::DeepSeek, matter, decision), None);
            }
        }
        assert!(request(Agent::Pi, &finished).takes_answer() && !request(Agent::Pi, &failed).stays());
    }

    #[test]
    fn hooks_of_one_agent_are_silent_in_another() {
        let stop = json!({ "hook_event_name": "Stop", "session_id": "s", "last_assistant_message": "Done." });
        let with = |name: &str, value: &str| {
            let mut input = stop.clone();
            input[name] = json!(value);
            input
        };
        assert!(matter(stop.clone()).is_some());
        // What another agent means by these names does no harm
        let mut other = stop.clone();
        other.as_object_mut().unwrap().extend(json!({ "reason": { "a": 1 }, "message": [], "text": 1, "notification_type": null, "page": "a" }).as_object().unwrap().clone());
        assert!(matter(other).is_some());
        // Cursor reads the settings of Claude Code, and Grok those of both
        assert_eq!(matter(with("cursor_version", "3.1.0")), None);
        assert_eq!(matter(with("hookEventName", "stop")), None);
        assert_eq!(matter_of(Agent::Cursor, with("hookEventName", "stop")), None);
        let mut cursor = with("cursor_version", "3.1.0");
        cursor["hook_event_name"] = json!("stop");
        assert!(matter_of(Agent::Cursor, cursor).is_some() && matter_of(Agent::Grok, with("hookEventName", "stop")).is_some());
    }

    #[test]
    fn opencode_says_what_it_would_allow_for_good() {
        let request = |agent, action: &str, resources: Value| {
            let suggestions = json!([{ "type": "save", "action": action, "resources": resources }]);
            matter_of(agent, json!({ "hook_event_name": "PermissionRequest", "tool_name": action, "tool_input": { "command": "git push" }, "permission_suggestions": suggestions })).unwrap()
        };
        let rules = |matter: &Matter| match matter {
            Matter::Permission { updates, grants, .. } if grants.is_empty() => lasting_rules(Agent::OpenCode, updates),
            other => panic!("{other:?}"),
        };
        let always = |matter: &Matter| output(Agent::OpenCode, matter, Decision::AllowInProject);
        let push = request(Agent::OpenCode, "shell", json!(["git push *", "cd *"]));
        assert_eq!((rules(&push), always(&push)), (vec!["shell: git push *".to_string(), "shell: cd *".into()], Some(json!({ "decision": "always" }))));
        assert_eq!(output(Agent::OpenCode, &push, Decision::AllowForSession), None);
        // Everything is said in words, and nothing hides in a rule
        for all in ["*", "**", "* *"] {
            assert_eq!(rules(&request(Agent::OpenCode, "edit", json!([all]))), ["edit (everything with it)"], "{all}");
        }
        assert_eq!(rules(&request(Agent::OpenCode, "shell", json!(["a\u{200b}\nb *"]))), ["shell: a\\u{200b}⏎b *"]);
        // "Always" saves all of them, so one that nobody can read takes the button away
        let long = "x".repeat(LONGEST_RULES);
        for resources in [json!([]), json!(null), json!("*"), json!(["git push *", 5]), json!(["git push *", ""]), json!(["git push *", " "]), json!(["git push *", long]), json!(vec!["ls *"; MOST_RULES + 1])] {
            let request = request(Agent::OpenCode, "shell", resources.clone());
            assert!(rules(&request).is_empty() && always(&request).is_none(), "{resources}");
        }
        // Such a name would allow other tools too
        for action in ["*", "she?l", ""] {
            assert!(always(&request(Agent::OpenCode, action, json!(["git push *"]))).is_none(), "{action}");
        }
        // The others do not know this answer
        for agent in [Agent::ClaudeCode, Agent::Codex, Agent::Pi] {
            assert_eq!(output(agent, &request(agent, "shell", json!(["git push *"])), Decision::AllowInProject), None);
        }
    }

    #[test]
    fn a_plugin_gets_short_answers() {
        let ask = |input: Value| matter_of(Agent::OpenCode, input).unwrap();
        let answer = |matter: &Matter, decision| output(Agent::OpenCode, matter, decision);
        let finished = ask(json!({ "hook_event_name": "Stop", "last_assistant_message": "Done." }));
        assert_eq!(answer(&finished, Decision::Text("Go on".into())), Some(json!({ "text": "Go on" })));
        let permission = ask(json!({ "hook_event_name": "PermissionRequest", "tool_name": "shell", "tool_input": { "command": "git push", "asks for": ["git push"] } }));
        assert!(matches!(&permission, Matter::Permission { details, .. } if details == "command: git push\nasks for: [\"git push\"]"));
        assert_eq!(answer(&permission, Decision::Allow), Some(json!({ "decision": "once" })));
        assert_eq!(answer(&permission, Decision::Deny), Some(json!({ "decision": "reject" })));
        let words = answer(&permission, Decision::Text("not today".into())).unwrap();
        assert!(words["decision"] == "reject" && words["message"].as_str().unwrap().ends_with("not today"));
        // There is no button for these
        assert_eq!((answer(&permission, Decision::AllowForSession), answer(&permission, Decision::AllowInProject)), (None, None));
        assert!(matches!(&permission, Matter::Permission { updates, .. } if lasting_rules(Agent::OpenCode, updates).is_empty()));
        let question = ask(json!({ "hook_event_name": "PreToolUse", "tool_name": "question", "tool_input": { "questions": [{ "question": "Which?" }] } }));
        assert_eq!(answer(&question, Decision::Answers(vec!["Blue".into()])), Some(json!({ "answers": ["Blue"] })));
        let waits = matter_of(Agent::Pi, json!({ "hook_event_name": "Notification", "notification_type": "ui_prompt", "message": "Allow rm?" }));
        assert_eq!(waits, Some(Matter::Waits { text: "Allow rm?".into() }));
    }
}
