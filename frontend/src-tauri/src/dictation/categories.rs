//! Kinds of programs, so that a mode does not need a list of all of them.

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

/// Beginnings of bundle identifiers in small letters
const APPS: &[(Category, &[&str])] = &[
    (Mail, &["com.apple.mail", "com.microsoft.outlook", "com.readdle.smartemail", "com.superhuman", "it.bloop.airmail", "org.mozilla.thunderbird", "com.mimestream", "ch.protonmail"]),
    (Messages, &[
        "com.apple.mobilesms", "ru.keepcoder.telegram", "com.tdesktop.telegram", "org.telegram.desktop", "net.whatsapp", "com.tinyspeck.slackmacgap",
        "com.hnc.discord", "com.microsoft.teams", "us.zoom.xos", "org.whispersystems.signal", "com.facebook.archon", "com.viber.osx", "com.vk.messenger",
        "im.beeper", "com.automattic.beeper", "com.google.chat", "jp.naver.line",
    ]),
    (Assistants, &["com.anthropic.claudefordesktop", "com.openai.chat", "ai.perplexity.mac", "com.google.gemini", "ai.elementlabs.lmstudio"]),
    (Writing, &[
        "com.apple.notes", "com.apple.textedit", "com.apple.iwork.pages", "com.microsoft.word", "md.obsidian", "notion.id", "net.shinyfrog.bear",
        "com.ulyssesapp", "com.evernote", "com.craft.craft", "com.lukilabs.lukiapp", "com.logseq", "pro.writer.mac", "com.soulmen.ulysses", "com.agiletortoise.drafts",
    ]),
    (Code, &[
        "com.microsoft.vscode", "com.todesktop", "com.jetbrains", "dev.zed", "com.exafunction", "com.apple.dt.xcode", "com.panic.nova", "com.sublimetext",
        "com.google.android.studio", "com.barebones.bbedit",
    ]),
    (Terminal, super::TERMINALS),
    (Browser, &[
        "com.apple.safari", "com.google.chrome", "org.mozilla.firefox", "company.thebrowser", "com.microsoft.edgemac", "com.brave.browser", "com.operasoftware",
        "com.vivaldi", "ru.yandex.desktop.yandex-browser", "com.kagi.kagimacos", "ai.perplexity.comet", "app.zen-browser", "org.chromium.chromium",
    ]),
    (Social, &["com.atebits.tweetie-mac", "com.twitter", "com.linkedin", "com.tapbots.ivory", "com.reddit"]),
    (Design, &["com.figma", "com.bohemiancoding.sketch", "com.adobe.photoshop", "com.adobe.illustrator", "com.adobe.indesign", "com.canva", "com.framer", "com.seriflabs", "com.linearity"]),
];

const SITES: &[(Category, &[&str])] = &[
    (Mail, &["mail.google.com", "outlook.live.com", "outlook.office.com", "mail.yandex.ru", "mail.ru", "mail.proton.me", "fastmail.com", "icloud.com/mail"]),
    (Messages, &["web.telegram.org", "web.whatsapp.com", "app.slack.com", "discord.com", "teams.microsoft.com", "messenger.com", "chat.google.com", "messages.google.com"]),
    (Assistants, &["claude.ai", "chatgpt.com", "gemini.google.com", "perplexity.ai", "copilot.microsoft.com", "grok.com", "chat.deepseek.com", "aistudio.google.com"]),
    (Writing, &["docs.google.com", "notion.so", "app.notion.com", "medium.com", "substack.com", "coda.io", "quip.com"]),
    (Code, &["github.com", "gitlab.com", "bitbucket.org", "stackoverflow.com", "codepen.io", "replit.com"]),
    (Social, &["x.com", "twitter.com", "linkedin.com", "facebook.com", "instagram.com", "reddit.com", "threads.net", "vk.com", "bsky.app"]),
    (Design, &["figma.com", "canva.com", "miro.com", "framer.com"]),
];

pub fn of_app(id: &str) -> Option<Category> {
    let id = id.to_lowercase();
    APPS.iter().find(|(_, apps)| apps.iter().any(|app| id.starts_with(app))).map(|(category, _)| *category)
}

/// `host` as "mail.google.com". The longest site wins, so that mail is not the same as its company.
pub fn of_site(host: &str) -> Option<Category> {
    let sites = SITES.iter().flat_map(|(category, sites)| sites.iter().map(move |site| (*category, *site)));
    let belongs = |site: &str| host == site || host.ends_with(&format!(".{site}"));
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
        assert_eq!(of_site("mail.google.com"), Some(Mail));
        assert_eq!(of_site("gist.github.com"), Some(Code));
        assert_eq!(of_site("notgithub.com"), None);
    }
}
