# Change the dictation language

Tell Talkloft which language you speak, so speech recognition and cleanup follow that language. This guide is for people who dictate in English, or who want to load a language pack from a file.

The dictation language is separate from the app language. The app language changes the text of the desktop app:

- The settings window, the recording pill, and the preview panel.
- The menu bar menu and its warnings.
- File dialog titles and the macOS permission prompts.

It does not change the cleanup prompt or the command-line tool.

## Pick the dictation language

1. Open **General > Input**.
2. Under **Language**, choose a **Dictation language**. Each language comes from a language pack.
3. Optional: under **Mixed-in languages**, turn on the languages you mix into your speech.

The built-in packs are:

| Pack | Status | Mixed-in languages |
| --- | --- | --- |
| Korean | Stable. The default. | English |
| English | **Experimental**. Evaluated with synthetic voices only. | None |

A profile can override the language sent to speech recognition with **Dictation language** on its **Dictation** tab: **Korean**, **English**, or **Auto-detect**. The cleanup rules still come from the language pack chosen here.

**Detect language automatically** lets speech recognition work out the spoken language by itself. When it is off, speech recognition uses the dictation language.

## See and turn off pack dictionary entries

A language pack brings its own dictionary. Open **Dictionary** and find the **From the <pack> pack** group below your own entries. You can turn off an entry or copy it into your own dictionary. Your own entries win over pack entries with the same term.

## Import a language pack from a file

Import packs with the `talkloft` command-line tool:

```bash
/Applications/Talkloft.app/Contents/MacOS/talkloft packs import <path to pack.yaml>
```

The command shows the pack's details and the full rules it adds to the cleanup prompt. Read them, then run the same command with `--yes` to import. The command-line tool prints Korean text for now; only the desktop app's interface is translated. An imported pack is used only after you choose it as the dictation language.

To write a pack for a new language, see [Language packs in CONTRIBUTING.md](../../../../CONTRIBUTING.md#language-packs).

## Next steps

- [Set up profiles for your apps](set-up-profiles.md)
