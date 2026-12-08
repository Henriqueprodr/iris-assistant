# Security

Please report vulnerabilities privately through GitHub's **Report a vulnerability** (Security → Advisories) on this repository, rather than in a public issue. You'll get a response within a week.

Iris runs locally and has no servers of its own. Things worth knowing:
- **Permissions:** Microphone, Speech Recognition, Screen Recording, Accessibility and Automation. With Accessibility and computer control on, Iris can click, type, run AppleScript and shell commands and read/write files. Each ability has its own switch in Settings → Computer Control, and *Ask first* (risky actions or every step) gates them.
- **Keys:** Anthropic/OpenAI API keys you enter are stored in `~/Library/Application Support/Iris/settings.json` (readable only by your user). With the Claude subscription brain, the login stays in Claude Code and Iris never sees it.
- **Network:** only the brain you chose (Claude Code, a custom Anthropic-compatible endpoint, api.anthropic.com or api.openai.com), web pages it is asked to search or read, and HTTP APIs you add to a project.
- **Local control socket:** `~/Library/Application Support/Iris/control.sock` lets the MCP server Claude Code starts (`--mcp-control`) ask the app for permission to act.

Supported versions: the latest release.
