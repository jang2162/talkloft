# Tune cleanup in the playground

Try different settings on one recording, compare the results stage by stage, and save the settings you like as a profile. This guide is for people whose cleanup changes their tone or gets terms wrong.

The playground does not change your settings while you experiment. Only **Save as Profile…** writes anything.

## 1. Pick an input

1. Open **Playground** in the settings window.
2. Choose a **Starting profile**. Its saved values fill every field. Choose **No profile (defaults)** to start from the values in **General**.
3. In the **Input** stage, pick an **Input source**:
   - **Recording**: press **Record and Run**, speak, and press **Stop and Run**. Recording stops by itself after 5 minutes.
   - **Past dictation**: pick one from your history. It runs from speech recognition if its audio was kept, otherwise from the dictionary stage.
   - **Text**: type text. It runs from the dictionary stage.

Playground runs are not added to your history. They do not type into other apps or touch the clipboard. Each run's input and results are kept in `~/Library/Application Support/talkloft/data/playground/runs/`.

## 2. Change values and rerun

The result is shown as five stages from left to right: **Input**, **Speech Recognition**, **Dictionary**, **LLM Cleanup**, and **Checks & Result**. Each stage shows the text after that stage, with changes highlighted.

1. Change a field in any stage, for example the **Style** or **Extra instructions** in **LLM Cleanup**. Changed fields get a colored border.
2. Press **Rerun from Changed Stage**. The button shows how many speech recognition and LLM calls the run makes. More than 100 calls asks you once more.
3. Compare the starting profile's result with the current result below the stages.

Fields marked **Shared** apply to all profiles when saved. Fields marked **Device** are for experiments only and are never saved. To undo all changes, press **Reset All**.

## 3. Save as a profile

1. Press **Save as Profile…**.
2. Choose **Create a new profile** or **Overwrite** the starting profile.
3. Optional: turn on **Also save shared fields**.
4. Under **Check Before Saving**, press **Run Check**. Talkloft reruns your last 20 dictations with the old and new values and compares the results. You can turn the check off to save right away.
5. Save.

Saving is recorded in the change log as "Playground". You can undo it from the log on the **Import & Export** screen.

## Work with an AI agent

The `talkloft` command-line tool and its MCP server open the same traces and reruns to agents such as Claude Code. Run `talkloft --help` for the commands. The command-line tool prints Korean text for now; only the desktop app's interface is translated. The command-line tool is inside the app at `/Applications/Talkloft.app/Contents/MacOS/talkloft`.

## Next steps

- [Set up profiles for your apps](set-up-profiles.md)
