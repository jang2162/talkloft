# Review text before it is typed

Check the cleaned-up text in the preview panel, change it by typing or by voice, and then insert it. This guide is for people who dictate prompts or documents where every word matters.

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

The panel opens where the recording pill was. It is a text editor that holds the whole text, with the cursor at the end. Click anywhere and type to change the text.

The top line shows the app the text goes into and the profiles you can switch to. To see which models and prompt produced the text, use the info button on the right.

If you start another dictation before the panel opens, the panel waits until you finish recording. The pill then shows **Earlier text is waiting**.

## Insert or cancel

| Key | What it does |
| --- | --- |
| <kbd>⌘</kbd><kbd>Enter</kbd> | Insert |
| <kbd>⌘</kbd><kbd>⇧</kbd><kbd>Enter</kbd> | Insert, then press Enter to send |
| <kbd>Enter</kbd> | Start a new line |
| <kbd>⌘</kbd><kbd>Z</kbd> | Undo typing, a voice edit, or a cleanup with another profile |
| <kbd>⌘</kbd><kbd>⇧</kbd><kbd>Z</kbd> | Redo |
| <kbd>⌘</kbd><kbd>1</kbd>–<kbd>⌘</kbd><kbd>9</kbd> | Clean up the whole text again with another profile |
| <kbd>Esc</kbd> | Stop a voice edit or cleanup that is running. Otherwise, close what is open on top, then cancel the preview. |

Cleaning up again replaces your changes. Press <kbd>⌘</kbd><kbd>Z</kbd> to get them back.

To see every key you can use now, press **All keys** at the bottom of the panel.

After you cancel, the result stays in the history. You can paste it later with the **Paste last result again** shortcut. Set it in **General > Input**.

## Change the text by voice

| To do this | Start with | Then say |
| --- | --- | --- |
| Change the whole text | <kbd>⌘</kbd><kbd>K</kbd> or **Edit all** | What to change, such as "make it shorter" |
| Change one part | Select it, then <kbd>⌘</kbd><kbd>J</kbd> or **Edit** | What to change, such as "make this a list" |
| Say one part again | Select it, then <kbd>⌘</kbd><kbd>R</kbd>, **Say again**, or the record shortcut | The new text for that part |
| Add text at the cursor | With nothing selected, the record shortcut | The text to add |

1. Start with one of the keys or buttons above.
2. Speak. You cannot type in the panel until the edit is done.
3. To finish, press the same key again, the record shortcut, or <kbd>Enter</kbd>, or use **Done**. If you held the record shortcut to start, release it.

Talkloft underlines the part that changed. Press <kbd>⌘</kbd><kbd>Z</kbd> to undo it.

**Edit all** and **Edit selection** need a language model. If the profile has cleanup turned off, you cannot use them.

### If a voice edit fails

Your text stays as it was. The panel shows the reason and the words it heard. Press **Try again** to run the same words again without speaking, or choose another way to use them.

The panel forgets those words when you start another voice edit, type in the text, or close the panel.

### If an edit takes too long

Talkloft waits up to 15 seconds for each provider and 30 seconds for one edit. To change these limits, set `llm.edit_timeout_ms` and `llm.edit_budget_ms` in your settings file and import it.

If cleanup goes through a model relay, the relay has its own time limit for each language model. The default is 2 seconds, so an edit of a long text can fail early. Raise the limit in one of these places:

- In the admin console, set **Time limit (ms)** for that language model, for example to `15000`.
- In `relay.yaml`, set `timeout_ms` for that language model.

With a higher limit, dictation through the relay also waits longer when that model does not answer. See [Add inference servers and keys](self-host-server.md#add-inference-servers-and-keys).

### Change or remove the voice edit shortcuts

1. Open **General > Input** and find **Edit all**, **Edit selection**, and **Say again** under **Preview panel**.
2. To change a shortcut, press its key and then press the new key.
3. To remove a shortcut, press the **✕** button next to its key. The buttons in the panel still work.

These shortcuts work only inside the panel. In other apps, the same keys do what they always do.

## Next steps

- [Use selected text](use-selected-text.md)
- [Tune cleanup in the playground](tune-cleanup-in-the-playground.md)
