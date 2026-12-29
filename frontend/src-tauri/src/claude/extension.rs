//! The file that adds Meetily to Claude Desktop (an MCP bundle).

use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;

/// The bundle holds only a launcher: the server is part of Meetily and is updated with it.
/// Node.js comes with Claude Desktop.
const LAUNCHER: &str = r#"const { spawn } = require('node:child_process');

const [program, ...args] = __COMMAND__;
const server = spawn(program, args, { stdio: ['pipe', 'pipe', 'inherit'] });
server.on('error', (error) => {
  console.error(`Could not start Meetily: ${error.message}`);
  process.exit(1);
});
server.on('exit', (code) => process.exit(code ?? 1));
process.stdin.pipe(server.stdin);
server.stdout.pipe(process.stdout);
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => server.kill());
"#;

pub fn write(target: &Path, server_command: &[String]) -> anyhow::Result<()> {
    let manifest = serde_json::json!({
        "manifest_version": "0.3",
        "name": "meetily",
        "display_name": "Meetily",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Search and read the meetings recorded with Meetily on this computer. If you allow it in Meetily, also your dictations and their vocabulary.",
        "author": { "name": "Meetily TinyASR" },
        "server": {
            "type": "node",
            "entry_point": "server/index.js",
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
    bundle.start_file("server/index.js", options)?;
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
        let file = dir.path().join("Meetily.mcpb");
        let command = ["/Applications/My \"App\".app/meetily".to_string(), "--mcp".into(), "/data dir".into()];
        write(&file, &command).unwrap();

        let mut bundle = zip::ZipArchive::new(std::fs::File::open(&file).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut text = String::new();
            bundle.by_name(name).unwrap().read_to_string(&mut text).unwrap();
            text
        };
        let manifest: serde_json::Value = serde_json::from_str(&read("manifest.json")).unwrap();
        assert_eq!(manifest["server"]["entry_point"], "server/index.js");
        assert_eq!(manifest["tools"].as_array().unwrap().len(), 10);
        let launcher = read("server/index.js");
        assert!(launcher.contains(r#"["/Applications/My \"App\".app/meetily","--mcp","/data dir"]"#));
    }
}
