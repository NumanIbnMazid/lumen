# Send reviewed Lumen actions to Towline

This integration sends selected meeting actions to your personal Towline Inbox. You review each task before sending. It does not automatically export a transcript, meeting title, assignee or inferred date.

The implementation is on the LUM-0357 feature branch and uses the durable-credential change merged in PR #580. This guide describes that implementation; it does not mean an installed release or every platform has been validated. Use matching Lumen and Towline builds with the integration enabled. The [tracking ticket](../project/tickets/desktop-quality/LUM-0357-towline-integration.md) distinguishes tested behavior from remaining release checks.

## Connect once

1. Use the Lumen account you intend to keep using before connecting. Read the account-boundary notes below if you have been using Lumen without signing in.
2. In Towline, open **Account → Connect Lumen** and create a named token. Its existing permission covers reading, creating, editing and deleting tasks, reading projects and labels, and managing task webhooks. It does not grant account or billing access. Keep the token private; the value is shown only once.
3. In Lumen, open **Automations → Towline**. Enter the HTTPS server origin and paste the token yourself. The default server is `https://towline.nim23.com`. Leave **Towline app origin (optional)** empty when the web app uses the same origin; otherwise enter the HTTPS origin where you open Towline. Origins must not include credentials, a path, query or fragment.
4. Choose **Connect Towline**. Check the displayed account and server. **Connected** requires verified native storage and a successful account/permission check. A locked, unavailable or unsupported credential store cannot report success.

Protected connector storage is implemented for macOS and Windows. Linux currently cannot connect through this protected-only integration. No plaintext or memory-only fallback is used. The macOS adapter was tested with a disposable synthetic entry across two processes; the installed app's identity and Windows runtime still need platform verification.

If setup reports **Unavailable**, use **Check connection** after restoring the network or unlocking the native store. A failed setup can leave a recoverable entry; **Disconnect Towline** removes it only after native deletion is verified. A failed disconnect keeps the connection visible so it can be retried.

## Review and send actions

Open a meeting's **Recap**, then choose **Send to Towline**. This takes a snapshot of the current editor's **Actions** section, including edits that have not yet reached the save timer. Every action starts unchecked.

Select specific actions and review **Task title**, **Notes (optional)** and **Due date (optional)**. Choose **Send selected to Inbox**. No assignee, date or transcript is inferred or attached. A source reference identifies the meeting without placing its title or transcript in the link. The current action-transfer UI links to the meeting; it does not infer a transcript timestamp.

Changes made to the recap after opening a review do not change that review. Close and reopen it to capture new actions. If the Towline account or server changes before delivery, sending is refused and the review stays available; it is never redirected to the replacement account.

## Retry, status and source links

The local transfer record is saved before a task request is sent. If delivery is interrupted, use **Retry saved transfer** in **Transfer history**. Retry uses the saved fields and destination. An exact repeat reuses its task rather than creating another; changed fields under that identity conflict rather than silently overwrite the original.

Identity uses the meeting, full action text with whitespace normalized, and the occurrence among identical actions. Rewording an action can create a new identity. This is not semantic duplicate detection: check existing history before deliberately transferring a reworded action.

**Refresh status** reads an existing linked task and shows the checked time. It does not recreate a deleted task. Status is observed on demand, not continuously mirrored back into the recap.

| State | What to do |
|---|---|
| Pending or Unavailable | Check the connection, then retry the saved transfer. Keep the original destination. |
| Open or Completed | Open the task or refresh to see its latest observed state. |
| Missing | The task is no longer available. Refresh will not recreate it. |
| Conflict | Inspect the existing task and saved fields before sending changed content. |

**Open in Towline** uses the saved task's app origin. The task's **Open in Lumen** action requires Lumen on that device and access to the referenced local meeting. It does not download or import a missing meeting. Installed cold-start/warm-start protocol handling remains an explicit release-validation item; frontend routing tests alone do not prove OS registration.

## Account and deletion boundaries

Connections and transfer histories belong to the current Lumen owner and the selected Towline account/server. Reconnecting another Towline account does not retarget old transfers. Return to the original connection to retry or refresh its receipts. Disconnecting Lumen keeps task history and existing remote tasks; it does not revoke the token on Towline. Revoke that named token in Towline when you no longer need it.

There is no automatic migration from a signed-out Lumen connection to a newly signed-in Lumen account. Finish pending signed-out transfers and disconnect that connection before first cloud sign-in. First sign-in can assign local meetings to the cloud owner; old signed-out transfer rows then remain stored but cannot be listed or retried through the connector. Signing out does not reverse that meeting ownership. It can expose the old signed-out connection for Disconnect, not restore access to those transferred meeting rows.

Before deleting a Lumen cloud account, disconnect its Towline connection or revoke its token in Towline. Existing cloud-account deletion retains local recordings and does not automatically erase the old connector metadata or native secret. Another Lumen account cannot adopt those credentials or transfers.

Moving a meeting to Trash keeps its transfer history for restoration. Permanently deleting the meeting removes its local saved action payloads across all connector owners and destinations. It does not delete tasks already created in Towline. These actions are separate so that deleting a recording cannot silently delete your task list.

## Hosting and remaining setup

No extra recurring integration service or AI call is required. Both apps and the existing Towline API must be available for a network transfer. Local hosting still depends on the host staying awake and reachable. The owner enters the actual token; synthetic verification never substitutes for that setup.

For operators, use the isolated synthetic checks in the [desktop testing runbook](11-LIVE-DESKTOP-TESTING.md#towline-connection-and-reviewed-action-transfer-lum-0357). Do not use private recordings or overwrite the installed app's protocol handler to test release behavior.
