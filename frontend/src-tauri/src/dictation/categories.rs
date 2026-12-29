//! Kinds of programs, so that a mode does not need a list of all of them.

use super::modes;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Mail,
    Messages,
    /// Chats with a language model
    Assistants,
    Writing,
    Code,
    Terminal,
    Browser,
    Social,
    Design,
}

use Category::*;

impl Category {
    /// As in the file of the modes
    pub fn id(self) -> String {
        serde_json::to_value(self).ok().and_then(|id| id.as_str().map(str::to_string)).unwrap_or_default()
    }

    /// For the language model, which may not know the program by its name
    pub fn in_words(self) -> &'static str {
        match self {
            Mail => "mail",
            Messages => "messages",
            Assistants => "chat with an AI assistant",
            Writing => "notes and documents",
            Code => "software development",
            Terminal => "terminal",
            Browser => "web browser",
            Social => "social network",
            Design => "design",
        }
    }
}

/// Beginnings of bundle identifiers in small letters
const APPS: &[(Category, &[&str])] = &[
    (Mail, &["com.apple.mail", "com.microsoft.outlook", "com.readdle.smartemail", "com.superhuman", "it.bloop.airmail", "org.mozilla.thunderbird", "com.mimestream", "ch.protonmail"]),
    (Messages, &[
        "com.apple.mobilesms", "ru.keepcoder.telegram", "com.tdesktop.telegram", "org.telegram.desktop", "net.whatsapp", "com.tinyspeck.slackmacgap",
        "com.hnc.discord", "com.microsoft.teams", "us.zoom.xos", "org.whispersystems.signal", "com.facebook.archon", "com.viber.osx", "com.vk.messenger",
        "im.beeper", "com.automattic.beeper", "com.google.chat", "jp.naver.line",
    ]),
    // Also those that only show coding agents. The identifiers of these and of the editors are from the zap lists of
    // <https://formulae.brew.sh/cask/>, read in December 2026.
    (Assistants, &[
        "com.anthropic", "com.openai.chat", "com.openai.codex", "ai.perplexity.mac", "com.google.gemini", "ai.elementlabs.lmstudio", "com.electron.ollama",
        "jan.ai", "app.msty", "com.kangfenmao.cherrystudio", "co.podzim.bolt", "app.chatwise", "com.quora.poe", "com.nomic-ai.gpt4all", "com.anythingllm",
        "com.openwebui", "com.lobehub", "xyz.chatboxapp", "com.microsoft.copilot", "com.microsoft.m365copilot", "com.github.githubapp",
        "com.moonshot.kimichat", "com.bot.pc.doubao", "com.tencent.yuanbao", "im.manus", "com.nousresearch.hermes", "com.wefonk.deepchat", "com.5ire",
        "ai.chatall", "notfullin.com.macai", "com.electron.goose", "ai.opencode", "co.anomaly.opencode", "com.conductor.app", "com.nimbalyst",
        "com.stravu.crystal", "com.t3tools.t3code", "com.krzyzanowskim.commander", "com.aionui", "com.lukilabs.craft-agent", "com.differentai.openwork",
        "opcode.asterisk", "ai.factory", "com.electron.factory", "com.ampcode", "com.superset", "sh.waku", "com.emdash", "com.idealapp.clarc", "bot.cline",
        "com.electron.sculptor", "com.deepseek", "com.zhipu.chatglm", "com.alibaba.tongyi", "me.proton.lumo", "tech.baye.opencat", "app.mindmac", "com.yetone.alma",
        "com.raycast.agents", "com.apple.siri", "chat.atomic", "dev.bb.desktop", "dev.agent-orchestrator", "com.eigent", "dev.empryo", "wiki.qaq.flow",
        "com.madda.ghostex", "com.glean.desktop", "com.harklabs.hark", "tv.medal.highlight", "com.hive.app", "sh.kettu", "com.genos.littlebird", "com.maestro.app",
        "com.myagents", "dev.nod.desktop", "inc.synth.onit", "app.openbot", "bot.molt", "com.openhuman", "com.openworker", "com.dinoki.osaurus",
        "com.parallel-code", "sh.paseo", "co.podzim.pdfpals", "com.earendil.pi-roam", "com.pickle.desktop", "com.mikemcquaid.sanductor", "com.k9i.ccpocket",
        "sh.tutti", "com.workbuddy", "com.tencent.workbuddy", "org.local.studio", "io.github.zenolab124.monet", "dev.getcmd", "dev.cloudroom",
    ]),
    (Writing, &[
        "com.apple.notes", "com.apple.textedit", "com.apple.iwork.pages", "com.microsoft.word", "md.obsidian", "notion.id", "net.shinyfrog.bear",
        "com.ulyssesapp", "com.evernote", "com.craft.craft", "com.lukilabs.lukiapp", "com.logseq", "pro.writer.mac", "com.soulmen.ulysses", "com.agiletortoise.drafts",
    ]),
    (Code, &[
        "com.microsoft.vscode", "com.todesktop", "com.jetbrains", "dev.zed", "com.exafunction", "com.apple.dt.xcode", "com.panic.nova", "com.sublimetext",
        "com.google.android.studio", "com.barebones.bbedit", "com.vscodium", "com.visualstudio.code", "com.voideditor", "com.google.antigravity", "dev.kiro",
        "com.trae", "com.qoder", "com.tencent.codebuddy", "dev.zcode", "io.lapce", "com.macromates.textmate", "org.gnu.emacs", "org.vim", "com.qvacua.vimr",
        "com.neovide", "com.cate.app", "com.mongrel.desktop", "com.rstudio", "co.posit.positron", "org.jupyter", "com.electron.jupyterlab", "org.spyder-ide",
    ]),
    (Terminal, super::TERMINALS),
    (Browser, &[
        "com.apple.safari", "com.google.chrome", "org.mozilla.firefox", "company.thebrowser", "com.microsoft.edgemac", "com.brave.browser", "com.operasoftware",
        "com.vivaldi", "ru.yandex.desktop.yandex-browser", "com.kagi.kagimacos", "ai.perplexity.comet", "app.zen-browser", "org.chromium.chromium",
        "com.openai.atlas",
    ]),
    (Social, &["com.atebits.tweetie-mac", "com.twitter", "com.linkedin", "com.tapbots.ivory", "com.reddit"]),
    (Design, &["com.figma", "com.bohemiancoding.sketch", "com.adobe.photoshop", "com.adobe.illustrator", "com.adobe.indesign", "com.canva", "com.framer", "com.seriflabs", "com.linearity"]),
];

const SITES: &[(Category, &[&str])] = &[
    (Mail, &["mail.google.com", "outlook.live.com", "outlook.office.com", "mail.yandex.ru", "mail.ru", "mail.proton.me", "fastmail.com", "icloud.com/mail"]),
    (Messages, &["web.telegram.org", "web.whatsapp.com", "app.slack.com", "discord.com", "teams.microsoft.com", "messenger.com", "chat.google.com", "messages.google.com"]),
    (Assistants, &[
        "claude.ai", "chatgpt.com", "gemini.google.com", "perplexity.ai", "copilot.microsoft.com", "grok.com", "chat.deepseek.com", "aistudio.google.com",
        "claude.com", "openai.com", "notebooklm.google.com", "jules.google.com", "m365.cloud.microsoft", "copilot.cloud.microsoft", "x.com/i/grok", "poe.com",
        "meta.ai", "chat.mistral.ai", "huggingface.co/chat", "kimi.com", "doubao.com", "yuanbao.tencent.com", "chat.qwen.ai", "z.ai", "manus.im", "you.com",
        "phind.com", "duck.ai", "character.ai", "t3.chat", "typingmind.com", "giga.chat", "alice.yandex.ru", "lovable.dev", "v0.app", "bolt.new", "cursor.com",
        "devin.ai", "anthropic.com", "deepseek.com", "assistant.kagi.com", "kagi.com/assistant", "lumo.proton.me", "search.brave.com/ask", "chat.baidu.com",
        "qianwen.com", "tongyi.com", "chatglm.cn", "app.warp.dev", "platform.warp.dev",
        // The searches that answer with a chat: https://support.google.com/websearch/answer/16011537
        "google.com/ai", "bing.com/chat", "bing.com/copilotsearch",
    ]),
    (Writing, &["docs.google.com", "notion.so", "app.notion.com", "medium.com", "substack.com", "coda.io", "quip.com"]),
    (Code, &["github.com", "gitlab.com", "bitbucket.org", "stackoverflow.com", "codepen.io", "replit.com", "github.dev", "vscode.dev", "codesandbox.io", "stackblitz.com"]),
    (Social, &["x.com", "twitter.com", "linkedin.com", "facebook.com", "instagram.com", "reddit.com", "threads.net", "vk.com", "bsky.app"]),
    (Design, &["figma.com", "canva.com", "miro.com", "framer.com"]),
];

pub fn of_app(id: &str) -> Option<Category> {
    let id = id.to_lowercase();
    APPS.iter().find(|(_, apps)| apps.iter().any(|app| id.starts_with(app))).map(|(category, _)| *category)
}

/// The longest site wins, so that mail is not the same as its company. A site can be only a folder of its host.
pub fn of_site(url: &str) -> Option<Category> {
    let host = modes::host(url)?;
    let address = url.split_once("://").map_or(url, |(_, rest)| rest).split(['?', '#']).next()?;
    let path = address.split_once('/').map_or("", |(_, path)| path);
    let sites = SITES.iter().flat_map(|(category, sites)| sites.iter().map(move |site| (*category, *site)));
    let belongs = |site: &str| {
        let (site, folder) = site.split_once('/').unwrap_or((site, ""));
        let is_below = path.strip_prefix(folder).is_some_and(|rest| folder.is_empty() || rest.is_empty() || rest.starts_with('/'));
        is_below && (host == site || host.ends_with(&format!(".{site}")))
    };
    sites.filter(|(_, site)| belongs(site)).max_by_key(|(_, site)| site.len()).map(|(category, _)| category)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_and_sites_have_their_kind() {
        assert_eq!(of_app("com.microsoft.VSCode"), Some(Code));
        assert_eq!(of_app("com.apple.Terminal"), Some(Terminal));
        assert_eq!(of_app("org.example.unknown"), None);
        // One company has a chat and a browser
        assert_eq!((of_app("com.openai.codex"), of_app("com.openai.atlas"), of_app("com.google.GeminiMacOS")), (Some(Assistants), Some(Browser), Some(Assistants)));
        assert_eq!((of_app("com.microsoft.Outlook"), of_app("com.microsoft.m365copilot")), (Some(Mail), Some(Assistants)));
        assert_eq!(of_site("mail.google.com"), Some(Mail));
        assert_eq!(of_site("gist.github.com"), Some(Code));
        assert_eq!(of_site("notgithub.com"), None);
    }

    #[test]
    fn a_kind_has_the_name_from_the_file() {
        for (kind, _) in APPS {
            assert_eq!(serde_json::from_value::<Category>(kind.id().into()).unwrap(), *kind);
        }
        assert_eq!((Mail.id().as_str(), Assistants.id().as_str()), ("mail", "assistants"));
    }

    #[test]
    fn a_site_can_be_a_folder() {
        for mail in ["https://www.icloud.com/mail/", "https://icloud.com/mail?a=/notes", "https://www.icloud.com/mail#compose"] {
            assert_eq!(of_site(mail), Some(Mail), "{mail}");
        }
        for other in ["https://www.icloud.com/", "https://www.icloud.com/notes/", "https://www.icloud.com/mailbox", "https://example.com/icloud.com/mail"] {
            assert_eq!(of_site(other), None, "{other}");
        }
        assert_eq!(of_site("https://mail.google.com/mail/u/0/#inbox"), Some(Mail));
        assert_eq!((of_site("https://x.com/i/grok?conversation=1"), of_site("https://x.com/home")), (Some(Assistants), Some(Social)));
    }
}
