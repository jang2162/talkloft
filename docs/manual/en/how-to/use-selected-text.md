# Use selected text

Use text you selected in another app, either as context for what you say or as text to rewrite by voice. This guide is for people who reply to messages or edit drafts with Talkloft.

Which mode you get depends on the shortcut you press.

| Shortcut | Mode | What the selected text is for | Result |
| --- | --- | --- | --- |
| Record shortcut or a profile shortcut | Context | Reference, such as a message you reply to | Your speech is cleaned up with the selection as context. The selection is not overwritten. |
| **Edit selected text** shortcut | Command | The text to change. You say what to change. | The selection is rewritten as you said and replaced. |

## Reply with context

1. Select the text you want to refer to, for example a message in a chat app.
2. Press the record shortcut and say your reply.
3. The recording pill shows how many characters of selected text it includes. Press <kbd>Backspace</kbd> while recording to leave the selection out of this dictation.

Where the result goes:

- If the selection is in an editable field, Talkloft moves the cursor to the end of the selection and pastes there.
- If the selection is in text you cannot edit, such as a chat history or a web page, the preview panel opens. Click the field you want to type into, click the panel, and then press <kbd>⌘</kbd><kbd>Enter</kbd>.

## Rewrite the selection by voice

The **Edit selected text** shortcut has no default key.

1. Open **General > Input** and set the **Edit selected text** shortcut.
2. Select the text to change.
3. Press the shortcut and say what to change, for example "make it more polite" or "turn this into a list".
4. The preview panel shows the **Original selection** and the **New text** side by side. Press <kbd>⌘</kbd><kbd>Enter</kbd> to replace the selection. Before that, you can [change the new text by voice](review-before-typing.md#change-the-text-by-voice).

If the selection cannot be edited, Talkloft keeps the new text on the clipboard instead.

## When the selection is not read

Talkloft does not read the selection:

- In password fields.
- While macOS Secure Input is on.
- In apps on the exclusion list (`context.exclude_apps`), which holds password managers by default.

A selection longer than 4,000 characters is shortened in the middle in context mode. In command mode, Talkloft does not start and tells you why.

Selected text used as context is sent to the cleanup provider. See [Where your data goes](../data-and-privacy.md).

## Next steps

- [Review text before it is typed](review-before-typing.md)
