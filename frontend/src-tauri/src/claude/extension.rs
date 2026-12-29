//! The file that adds Tandem to Claude Desktop (an MCP bundle).

use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

/// The bundle holds only a launcher: the server is part of Tandem and is updated with it.
/// Node.js comes with Claude Desktop.
const LAUNCHER: &str = r#"const { spawn } = require('node:child_process');

const [program, ...args] = __COMMAND__;
const server = spawn(program, args, { stdio: ['pipe', 'pipe', 'inherit'] });
server.on('error', (error) => {
  console.error(`Could not start Tandem: ${error.message}`);
  process.exit(1);
});
server.on('exit', (code) => process.exit(code ?? 1));
process.stdin.pipe(server.stdin);
server.stdout.pipe(process.stdout);
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => server.kill());
"#;

/// In the folder of the data, where it stays. The second one is from before the app was called Tandem.
const FILES: [&str; 2] = ["Tandem.mcpb", "Meetily.mcpb"];
const LAUNCHER_FILE: &str = "server/index.js";

/// Writes the file for Claude Desktop.
pub fn prepare(data_dir: &Path, server_command: &[String]) -> anyhow::Result<PathBuf> {
    let [file, old] = FILES.map(|name| data_dir.join(name));
    write(&file, server_command)?;
    let _ = std::fs::remove_file(old);
    Ok(file)
}

/// The program that the extension starts, as it was when the user added it the last time
pub fn program(data_dir: &Path) -> Option<PathBuf> {
    let file = FILES.iter().find_map(|name| std::fs::File::open(data_dir.join(name)).ok())?;
    let launcher = std::io::read_to_string(zip::ZipArchive::new(file).ok()?.by_name(LAUNCHER_FILE).ok()?).ok()?;
    let command = launcher.lines().find_map(|line| line.strip_prefix("const [program, ...args] = ")?.strip_suffix(';'))?;
    serde_json::from_str::<Vec<String>>(command).ok()?.into_iter().next().map(PathBuf::from)
}

fn write(target: &Path, server_command: &[String]) -> anyhow::Result<()> {
    let manifest = serde_json::json!({
        "manifest_version": "0.3",
        // With another name there would be a second extension beside that of people who have added it before:
        // https://support.claude.com/en/articles/12592343. What Claude does with another author is not written there.
        "name": "meetily",
        "display_name": "Tandem",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Search and read the meetings recorded with Tandem on this computer. If you allow it in Tandem, also your dictations and their vocabulary.",
        "author": { "name": "Meetily TinyASR" },
        "server": {
            "type": "node",
            "entry_point": LAUNCHER_FILE,
            "mcp_config": { "command": "node", "args": ["${__dirname}/server/index.js"] }
        },
        "tools": super::server::tool_list(),
        "compatibility": { "platforms": ["darwin", "win32", "linux"] }
    });
    let launcher = LAUNCHER.replace("__COMMAND__", &serde_json::to_string(server_command)?);

    let mut bundle = zip::ZipWriter::new(std::fs::File::create(target)?);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    bundle.start_file("manifest.json", options)?;
    bundle.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    bundle.start_file(LAUNCHER_FILE, options)?;
    bundle.write_all(launcher.as_bytes())?;
    bundle.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn the_bundle_starts_the_server_of_the_installed_app() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(program(dir.path()), None);
        let command = |program: &str| [program.to_string(), "--mcp".into(), "/data dir".into()];
        let old = dir.path().join("Meetily.mcpb");
        write(&old, &command("/Applications/Old.app/meetily")).unwrap();
        assert_eq!(program(dir.path()).unwrap(), Path::new("/Applications/Old.app/meetily"));
        let file = prepare(dir.path(), &command("/Applications/My \"App\".app/meetily")).unwrap();
        assert!(!old.exists() && file.ends_with("Tandem.mcpb"));
        assert_eq!(program(dir.path()).unwrap(), Path::new("/Applications/My \"App\".app/meetily"));

        let mut bundle = zip::ZipArchive::new(std::fs::File::open(&file).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut text = String::new();
            bundle.by_name(name).unwrap().read_to_string(&mut text).unwrap();
            text
        };
        let manifest: serde_json::Value = serde_json::from_str(&read("manifest.json")).unwrap();
        assert_eq!(manifest["server"]["entry_point"], "server/index.js");
        // What Claude knows it by stays, what people read is new
        assert_eq!((&manifest["name"], &manifest["author"]["name"], &manifest["display_name"]), (&"meetily".into(), &"Meetily TinyASR".into(), &"Tandem".into()));
        assert_eq!(manifest["tools"].as_array().unwrap().len(), 10);
        let launcher = read("server/index.js");
        assert!(launcher.contains(r#"["/Applications/My \"App\".app/meetily","--mcp","/data dir"]"#));
    }
}
