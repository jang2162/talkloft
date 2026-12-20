# Review text before it is typed

Check the cleaned-up text in the preview panel, fix a sentence, and then insert it. This guide is for people who dictate prompts or documents where every word matters.

## Turn on the preview

Set it per profile. Open **Profiles**, select a profile, and choose an option on the **Typing** tab:

| Option | When the preview panel opens |
| --- | --- |
| **Type right away** | Never. The text is typed as soon as it is ready. |
| **Preview** | After every dictation. |

On a new install, the **AI Coding Tools** profile uses **Preview** and the other profiles use **Type right away**.

## Preview a single dictation

While you record, the recording pill shows two buttons:

| Button | Shortcut | What it does |
| --- | --- | --- |
| **Preview** | <kbd>Tab</kbd> | Opens the preview panel for this dictation only. Press it again to go back to typing right away. |
| **Done** | <kbd>Enter</kbd> | Stops recording. The text is typed right away or opens in the panel, as set for this dictation. |

If the profile already uses **Preview**, the pill shows **Opens in preview** instead of the **Preview** button. The same happens when you record with text selected that you cannot edit, or when Talkloft cannot tell whether you can edit it. In that case, press <kbd>Backspace</kbd> to leave the selection out, and the button comes back.

> [!NOTE]
> Talkloft takes <kbd>Tab</kbd> and <kbd>Enter</kbd> only while it records. During that time, you cannot use them in other apps. After recording ends, they work as usual.

If you hold a modifier key such as <kbd>Option</kbd> to record, the two shortcuts do not respond. Use the buttons, or tap the record shortcut to start instead of holding it.

## Change or remove the two shortcuts

1. Open **General > Input** and find **Preview this one** and **Finish and submit** under **Shortcuts**.
2. To change a shortcut, press its key and then press the new key.
3. To remove a shortcut, press the **✕** button next to its key. The button on the recording pill still works.

If another shortcut already uses the same key, Talkloft keeps that shortcut. The line below the key says which one it is.

## Read the panel

The panel splits the text into sentences. The top line shows the app the text goes into and how many sentences changed. Sentences that cleanup changed a lot carry a mark, such as **Tone changed**.

When you select a sentence, the panel highlights the changed words and shows what you said before cleanup.

## Keys

| Key | What it does |
| --- | --- |
| <kbd>↑</kbd> <kbd>↓</kbd> | Move between sentences |
| <kbd>E</kbd> or click | Edit the selected sentence |
| <kbd>⌘</kbd><kbd>E</kbd> | Edit all the text at once |
| <kbd>R</kbd> | Put back what you said before cleanup |
| Hold <kbd>Space</kbd> | Say the selected sentence again. It is cleaned up and replaces only that sentence. |
| <kbd>Delete</kbd> | Delete the selected sentence |
| <kbd>1</kbd>–<kbd>9</kbd> | Clean up the whole text again with another profile |
| <kbd>I</kbd> | Show which models and prompt produced the text |
| <kbd>Enter</kbd> | Insert |
| <kbd>⌘</kbd><kbd>Enter</kbd> | Insert, then press Enter |
| <kbd>Esc</kbd> | Cancel. The result stays in the history. |
| <kbd>?</kbd> | Show all keys for the current state |

After you cancel, you can still paste the result later with the **Paste last result again** shortcut. Set it in **General > Input**.

## Next steps

- [Use selected text](use-selected-text.md)
- [Tune cleanup in the playground](tune-cleanup-in-the-playground.md)
