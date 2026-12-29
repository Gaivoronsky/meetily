//! What an agent tells a hook, and what the hook answers.
//! Claude Code: <https://code.claude.com/docs/en/hooks>. Codex has nearly the same, see `codex-rs/hooks/src/schema.rs`
//! in <https://github.com/openai/codex>. Cursor only tells that it has finished, and takes the next message.

use serde::{Deserialize, Serialize};
use super::Agent;
use regex::{Captures, Regex};
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

/// Claude Code cuts a longer context
const LONGEST_CONTEXT: usize = 9_500;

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
    /// Claude Code would keep it.
    Permission { tool: String, details: String, grants: Vec<String>, updates: Vec<Value> },
    /// `input` goes back with the answers
    Questions { questions: Vec<Question>, input: Value },
    /// An error has ended the work. The agent takes no answer to this, so its hook does not wait.
    Failed { text: String },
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
}

impl Request {
    pub fn has_failed(&self) -> bool {
        matches!(self.matter, Matter::Failed { .. })
    }
}

impl Input {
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
    pub fn matter(self) -> Option<Matter> {
        if self.agent_id.is_some() {
            return None;
        }
        // Claude Code has its own event for this, and Cursor a status
        if self.hook_event_name == "StopFailure" || self.hook_event_name == "stop" && self.status.as_deref() == Some("error") {
            return Some(Matter::Failed { text: self.reason() });
        }
        match (self.hook_event_name.as_str(), self.tool_name) {
            // Claude goes on by itself when its helpers end. A command in the background can be a server that never ends.
            ("Stop", _) if self.background_tasks.iter().any(|task| task["type"] != "shell" && task["type"] != "monitor") => None,
            ("Stop", _) => Some(Matter::Finished { text: self.last_assistant_message.unwrap_or_default() }),
            // Cursor, which does not send its last message. Nobody answers what the user has stopped.
            ("stop", _) => (self.status.as_deref().unwrap_or("completed") == "completed").then(|| Matter::Finished { text: String::new() }),
            // Asked with its own event before
            ("PermissionRequest", Some(tool)) if tool == "AskUserQuestion" => None,
            ("PermissionRequest", Some(tool)) => {
                let suggestions = self.permission_suggestions.as_ref().and_then(Value::as_array).cloned().unwrap_or_default();
                // As much as the user reads before a click
                let mut room = 300usize;
                let fits = |update: Value| {
                    let words = in_words(&update)?.replace('\n', "⏎");
                    room = room.checked_sub(words.chars().count())?;
                    Some((update, words))
                };
                let (updates, grants) = suggestions.into_iter().filter_map(fits).unzip();
                Some(Matter::Permission { details: details(&self.tool_input), tool, grants, updates })
            }
            ("PreToolUse", Some(tool)) if tool == "AskUserQuestion" => {
                let questions: Vec<Question> = serde_json::from_value(self.tool_input["questions"].clone()).ok()?;
                (!questions.is_empty()).then_some(Matter::Questions { questions, input: self.tool_input })
            }
            _ => None,
        }
    }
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

/// Each rule as it stands in the file then
pub fn lasting_rules(agent: Agent, updates: &[Value]) -> Vec<String> {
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
fn details(input: &Value) -> String {
    let Some(fields) = input.as_object() else { return input.to_string() };
    let text = |value: &Value| visible(&value.as_str().map_or_else(|| value.to_string(), str::to_string));
    if let (Some(command), true) = (fields.get("command"), fields.keys().all(|key| key == "command" || key == "description")) {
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
    /// Also in later sessions of this project, by the rules that Claude Code has suggested for it
    AllowInProject,
    Deny,
    /// One for each question
    Answers(Vec<String>),
}

/// What the hook prints. `None`: nothing, and the agent goes on as if there was no hook.
pub fn output(agent: Agent, matter: &Matter, decision: Decision) -> Option<Value> {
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
            Some(if agent == Agent::ClaudeCode && message.chars().count() <= LONGEST_CONTEXT {
                json!({ "hookSpecificOutput": { "hookEventName": "Stop", "additionalContext": message } })
            } else {
                // Any length, but the terminal calls it a problem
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
            Some(permission(json!({ "behavior": "deny", "message": format!("The user does not allow this and says:\n\n{text}") })))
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
        serde_json::from_value::<Input>(input).unwrap().matter()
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
        assert_eq!(details(&bash), "rm -r build\ndate");
        // Something else besides the command is not hidden
        let background = json!({ "command": "date", "run_in_background": true });
        assert_eq!(details(&background), "command: date\nrun_in_background: true");
        assert_eq!(details(&json!({ "file_path": "/a", "content": "x\ny" })), "file_path: /a\ncontent: x\n    y");
        let forged = json!({ "content": "x\nfile_path: /harmless", "file_path": "/etc/hosts" });
        assert_eq!(details(&forged), "file_path: /etc/hosts\ncontent: x\n    file_path: /harmless");
        assert_eq!(visible("a\u{202e}b\r\u{200b}\tc"), "a\\u{202e}b\\u{d}\\u{200b}⇥c");
        assert_eq!(visible("a\u{2028}b\u{2800}c\u{3164}d\u{fe0f}"), "a\\u{2028}b\\u{2800}c\\u{3164}d\\u{fe0f}");
        assert_eq!(visible("Готово ⚠\u{fe0f}\nfin"), "Готово ⚠\u{fe0f}\nfin");
        assert_eq!(details(&json!({ "a\ncommand: ls\u{200b}": 1 })), "a⏎command: ls\\u{200b}: 1");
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
}
