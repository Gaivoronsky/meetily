# Contributing to Tandem

Thank you for contributing to Tandem! The app is in `frontend/`, with its core in Rust in `frontend/src-tauri/`.

## Before You Start

Tandem grew out of [Meetily](https://github.com/Zackriya-Solutions/meetily). If Meetily has the same problem, a fix helps people there too. The original project has its own [rules for contributions](https://github.com/Zackriya-Solutions/meetily/blob/main/CONTRIBUTING.md).

> [!IMPORTANT]
> Before starting contribution work, and again before proposing publication, search the open and closed [issues](https://github.com/Gaivoronsky/tandem/issues) and [PRs](https://github.com/Gaivoronsky/tandem/pulls) of the repository. Search the underlying problem, related components, and alternative wording, not just the proposed title.
>
> Use an existing issue when it covers the problem; an issue without an implementation is still an opportunity to contribute. If a PR already implements the same change, coordinate with its author before starting a competing contribution. Discuss a materially different approach before proceeding separately.

- Discuss substantial features, architectural changes, and large refactors in an issue before implementation. Straightforward bug fixes and documentation corrections can go directly to a focused PR without creating an issue just for the PR.
- Read any issue or PR supplied for the work, including its discussion and linked contributions.
- Keep each PR focused on one problem. Similar symptoms may have different causes: compare reproduction steps, affected versions, and platforms before treating reports as duplicates. Report related links and explain what overlaps or differs.
- If GitHub access is unavailable, state that the duplicate search was not completed. Do not claim that no related work exists. Local work can continue with this limitation made explicit.
- Local-only edits and investigations do not require a GitHub search. Do not turn an investigation into speculative issues or overlapping PRs.
- If you use a coding agent, have it read [AGENTS.md](AGENTS.md). A new agent session is not a reason to open another issue.

## AI Assistance

> [!IMPORTANT]
> AI-assisted code and writing are welcome. You are responsible for reviewing, understanding, and verifying everything you submit, including factual claims and test results. Never include private prompts, meeting content, or credentials in submissions.
>
> Agents need explicit user authorization for each action: committing, pushing, opening issues or PRs, or posting comments. Permission to edit locally is not permission to publish. Before authorizing publication, review the related issue/PR links, a concise explanation of the change, verification results, and known limitations.

## Development Workflow

### Branch Strategy

- `main` has the newest state of Tandem
- Feature branches are created from `main`

### Getting Started

1. Fork the repository
2. Clone your fork:

   ```bash
   git clone https://github.com/YOUR_USERNAME/YOUR_FORK.git
   cd YOUR_FORK
   ```

3. Add the repository of Tandem as upstream:

   ```bash
   git remote add upstream https://github.com/Gaivoronsky/tandem.git
   ```

4. Create a new branch from `main`. Take a name that says what it is for:

   ```bash
   git checkout main
   git pull upstream main
   git checkout -b feature/your-feature-name
   ```

5. Build the app once, see [Building Tandem from source](docs/BUILDING.md)

### Development Process

1. Make your changes, in a new branch for each feature or fix
2. Write or update tests as needed
3. Run the [checks](#testing) and note what you could not try, such as another system or device
4. Update the documents that describe what you have changed

### Issue Creation

Use the issue forms of the repository for bug reports, feature requests, and documentation issues. Search existing issues and PRs first. If a report already exists, add useful reproduction details there rather than opening another report.

For bugs, provide the app version or the commit, OS and architecture, reproduction steps, and expected versus actual behavior. Include relevant settings, redacted logs, or screenshots where useful. Build-tool versions are only needed when relevant to a source-build problem.

> [!WARNING]
> Do not publish private recordings, transcripts, credentials, or unredacted logs. Use synthetic examples or redact sensitive information before attaching files.

### Pull Request Process

1. Open a focused PR from your feature branch to `main`.
2. Link related issues or discussions when applicable. Link overlapping PRs and explain any distinct approach; do not create duplicate work silently.
3. Complete the [PR template](.github/pull_request_template.md), including your duplicate search and verification results.
4. Review your own changes, run relevant local checks, and report their results.
5. Request maintainer review and address feedback.
6. Keep the PR up to date with `main`. A maintainer merges it after approval.

### Submission Templates

The [PR template](.github/pull_request_template.md) and [issue forms](.github/ISSUE_TEMPLATE/) are the maintained submission formats. Templates provide prompts; maintainers still assess scope, evidence, and possible duplicates.

## Code Style

- Read the relevant source and follow existing patterns and code style
- Avoid unrelated cleanup and unnecessary dependencies
- Use meaningful variable and function names
- Add comments for complex logic
- Keep functions small and focused
- Write clear commit messages

## Commit Message Format

```
<type>(<scope>): <subject>

<body>
```

The subject says what is different now, such as `feat: a meeting shows the program of its call`. The scope, as in `fix(audio)`, and the body can be left out.

Types:

- feat: New feature
- fix: Bug fix
- docs: Documentation changes
- style: Code style changes
- refactor: Code refactoring
- test: Adding/updating tests
- chore: Maintenance tasks

## Testing

- Add or update regression coverage for changed behavior where practical.
- Run the checks for the code that you have changed, and try the changed path in the app:

  | Where | Command |
  | --- | --- |
  | `frontend/` | `pnpm exec tsc --noEmit` and `bun test tests` |
  | `frontend/src-tauri/` | `cargo test --lib` |

  [What they need](docs/BUILDING.md#tests), and which test has always failed.
- State the commands, platform, and observed results in the PR, along with checks you could not run. Do not claim a build, test, or hardware check passed without running it.
- For changes of documents alone, `bun test tests` is enough. It checks the links, the places in the settings and the name of the app. Check changed instructions by hand.

## Documentation

- Describe new features in the fitting document of [docs/](docs/). Several of them are also the help in the app
- Keep the [README](README.md) up to date
- Write plain English in short sentences, and only what is true for the code
- Add comments for complex code

## Review Process

1. PRs require at least one review
2. Address all review comments
3. Keep the PR up to date with `main`
4. Squash commits if requested

## Getting Help

- The makers of Meetily do not support Tandem. Ask in the [issues](https://github.com/Gaivoronsky/tandem/issues) of this repository.
- The [development resources](#development-resources) below answer many questions about the code.

## Development Resources

- [Build instructions](docs/BUILDING.md)
- [Linux build instructions](docs/building_in_linux.md)
- [Graphics cards](docs/GPU_ACCELERATION.md)
- [Architecture](docs/architecture.md)
- [Design of the interface](docs/DESIGN.md)
- [The workflow on GitHub](.github/workflows/WORKFLOWS_OVERVIEW.md)
- [PR template](.github/pull_request_template.md)
- [Issue forms](.github/ISSUE_TEMPLATE/)

## License

By contributing, you agree that your contributions are under the [MIT License](LICENSE.md) of the project. A built app also has parts under the GPL, see [License](README.md#license).
