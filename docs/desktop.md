# Working in the Agent window

## Continue a CLI session

Open the command palette with Cmd+K on macOS or Ctrl+K on Windows and Linux. Choose **Open Agent CLI session**, then select the project and conversation. For a live session, the CLI and the window show the same turn. Answer a question in either place. When the answer reaches the other client, its form closes.

Use **Ctrl+R** or type `/history` to search previous prompts across sessions. Press Enter to put the selected prompt in the editor. You can edit it before sending. Escape returns to the draft you had before the search. In an empty composer, the up and down arrows recall prompts from the current conversation.

For work on another computer, see [Remote sessions](remote-sessions.md).

## Snooze a conversation

Use the clock on a conversation to move it to **Snoozed**. Choose **Wake** to bring it back early. A new unread reply, a question, an approval request or a failed turn can also bring it back. A reply that was already unread when you chose Snooze stays deferred.

## Read math in replies

In Settings, open Appearance and turn on **Render math**. Agent draws inline and display formulas and fenced math blocks locally. Copy a formula from a reply to get its TeX source. Prices such as $5 and $10 stay in plain text. If a formula cannot be rendered, you can still read its source.

## Rename a conversation

Focus a conversation in the sidebar and press F2. Enter saves the new title. Escape keeps the old one.

For a writable Agent CLI session, open the title menu or right-click the sidebar row and choose **Regenerate title**. Wait for the current turn to finish first. The CLI asks the model for a title based on the first prompt. This leaves the conversation history unchanged. If the model rejects the request, the old title remains. Try again from the menu or enter a name with F2.

To assign a shortcut, bind `thread.regenerateTitle` in `~/.agents/app/keybindings.json`. This command has no default shortcut.

## Open a conversation in a separate window

On desktop, open **Settings → Labs**, acknowledge the warning and turn on **Thread pop-out windows**. Click the conversation title or right-click its sidebar entry and choose **Pop out into window**. You can also find this action in the command palette or assign a shortcut to `thread.popout`.

Choose **Show window** to bring the detached chat to the front without moving it. Use **Return to main window** in the separate window or **Bring back here** in the main window. The separate window saves the draft before returning the conversation. If saving fails, leave that window open and retry after correcting the error. Turning the Labs option off prevents new conversation windows and leaves the return action available.

A terminal can move between windows without restarting its shell. Browser pages stay in the main window. Choose **Return to main window to view browser** to go back to the page.

## Choose a browser profile

In **Settings → Browser → Browser profiles**, choose the default for new tabs. To open another profile, click **New panel tab** in the right panel and open the submenu beside **Browser**. Choose **Incognito** for a temporary session. Duplicating a tab keeps its profile. For a separate sign-in, choose a different profile.

To sign out of websites in one profile, open its options in **Settings → Browser → Browser profiles** and choose **Clear cookies and cache**. This affects every tab in that profile. **Remove profile and data** also removes the profile from the list. If the browser used that profile during this run, Agent deletes the remaining files on the next launch.

If a page crashes, Agent tries to reload it up to three times in 30 seconds. After another crash, choose **Reload** to try again. Reloading can discard text you entered on the page.

## Pair another device

Client access starts off. Open **Settings → Sharing & access** and review the address before turning it on. The listener binds to this computer's loopback interface. To use it from another device, you need a route to the listener such as an SSH forward or an HTTPS proxy you control. Adding an address in Settings tells Agent which name to accept. You still need to set up the route.

Choose **Create link**. Review the permissions, select the address the device will use, then scan the QR code on the device. Keep the link and code private. Each link works once and expires in five minutes. Under **Authorized clients**, revoke a device if it is lost or you want to change its permissions.

### Give a browser terminal access

A terminal can run programs and change files with your operating system privileges, including files outside the project. Only grant this to a browser you control.

1. With client access on, choose **Allow terminal pairing** and confirm.
2. Choose **Create terminal link**. Review the separate grant for reading sessions and running shell commands. Confirm and use the link over HTTPS or loopback.
3. On the device, open a session in a trusted project and choose its terminal. Private sessions and sessions with a permission limit cannot open a device terminal.

Under **Device terminals**, end one shell or all of them. Ending a shell can lose unsaved work. **Turn off terminal access** also cancels unused terminal links and revokes devices paired for terminal access. Ordinary device pairings stay in place.

## Use Agent in another app

Choose **Use Agent in another app (MCP)** from the command palette. Select the app and the access it needs. Review any sign-in request in **Sharing & access**. If the app or requested permissions are unfamiliar, deny the request. You can revoke a connected app later from **Authorized clients**.
