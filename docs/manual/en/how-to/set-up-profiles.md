# Set up profiles for your apps

Make Talkloft behave differently in different apps, for example plain cleanup for AI coding tools and casual tone for messengers. This guide is for people who dictate into more than one kind of app.

## How Talkloft picks a profile

When you press the record shortcut, Talkloft looks at the app in front:

1. A profile with its own shortcut always wins when you press that shortcut.
2. Otherwise, the first enabled profile whose target app matches is used.
3. Otherwise, the default profile is used. With no default profile, the values in **General** apply.

The profile is chosen when recording starts. Switching apps while you speak does not change it. The recording pill shows the profile name.

Talkloft comes with three profiles: **AI Coding Tools**, **Messenger**, and **Documents**. **Messenger** is the default profile, so apps that match no other profile are cleaned up in its casual style. **AI Coding Tools** has its own shortcut, the right <kbd>Command</kbd> key, which records with that profile in any app.

## Edit a profile

1. Open **Profiles** in the settings window and select a profile.
2. Change the values on each tab:

   | Tab | What you set |
   | --- | --- |
   | **Target** | The apps that use this profile, an optional window title pattern, and the profile's own shortcut |
   | **Dictation** | The processing mode (step by step or through a relay), and the speech recognition mode, model, and language for this profile |
   | **Cleanup** | Whether to clean up, the style, and extra instructions for the language model |
   | **Typing** | How the text is inserted: **Type right away** or **Preview**, and whether to press Enter after pasting |

Changes save right away.

## Add a target app

On the **Target** tab, add the apps installed on your Mac. To match only some windows, add a **Window title** pattern as a regular expression, for example `^#dev-.*`. When both are set, the app and the window title must both match.

## Give a profile its own shortcut

On the **Target** tab, under **Profile Shortcut**, press **Set shortcut** and press the keys. Talkloft refuses keys that would block typing in other apps, such as a letter without a modifier key.

To remove the shortcut, press the **✕** button next to its key. The profile still works in its target apps.

## Next steps

- [Review text before it is typed](review-before-typing.md)
- [Tune cleanup in the playground](tune-cleanup-in-the-playground.md)
