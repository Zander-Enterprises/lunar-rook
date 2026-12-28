# ADR 0134: Neutral palette, and no Hugging Face sign-in to start

Supersedes the surface and default-accent parts of [ADR 0047](0047-workspace-chrome-tint.md).

## Context

The coder panel hid its model settings until the user signed in to
Hugging Face, although the backend already ran turns on any provider.
Someone with only an API key, a ChatGPT plan or a local server could
not get past that screen. Separately, every workspace was tinted with a
hue derived from its id, chosen by nobody.

## Decision

- Model settings are always reachable. The signed-out panel offers
  "Choose a provider"; Hugging Face is one provider, listed after the
  user's own, with its sign-in on its own tab. An `Ollama` entry
  prefills a custom provider for `http://localhost:11434/v1`.
- Controls that use the Hugging Face account itself (trace sync, voice
  transcription) show only when that account is signed in.
- Surfaces and text are neutral: true black in the dark palette, white
  in the light one, with a near-white / near-black accent. A workspace
  gets a coloured accent only when the user picked its colour.
- Panels are flush and split by 1px lines. Type is Geist and Geist Mono.
- Colour is kept for meaning: links, git and diff status, warnings,
  syntax.
- Under Hyprland the window has no title bar.

## Rejected alternatives

- **Removing the Hugging Face provider.** It works, and hiding it costs
  nothing.
- **`decorations: false` for everyone.** GNOME, KDE, macOS and Windows
  users would lose their window controls.
