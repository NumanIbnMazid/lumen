# Native credential storage

Lumen's protected credential adapter uses macOS Keychain with `apple-native`
and Windows Credential Manager with `windows-native` from keyring 3.6.3.
Linux and other targets, or builds without `secure_token_storage`, explicitly
report protected storage as unavailable. They never select keyring's mock
backend. Linux Secret Service support requires a separate implementation and
platform validation; a kernel session keyring alone is not the durable store
contract.

The [upstream backend documentation](https://docs.rs/keyring/3.6.3/keyring/)
explains why backend features must be explicit. macOS and Windows use existing
locked dependency versions; enabling these features adds dependency edges to
their platform libraries. A successful synthetic test is not proof that a
particular machine's keychain is unlocked or accessible to its signed app.

## Protected-only contract

`credential_store::CredentialStore` separates confirmed absence from locked,
unavailable and invalid records. Backend diagnostics and secret values are
never included in its error messages. `set_verified` writes and reads the exact
value through a fresh native entry. `delete_verified` deletes and checks absence
through another fresh entry. Callers must propagate errors; neither helper
creates a plaintext file or falls back to process memory.

Read/modify/verify sequences must hold `NamespaceLock::for_credential` for the
same service/account namespace. Voiceprint and transcript production wrappers
use this cross-process lock, including when a development and packaged app run
at the same time. The stable app-data lock directory contains only owner-only,
nonsecret lockfiles; callers must not delete them. Lock acquisition is bounded
and reports locked storage if another process keeps the namespace busy. Tests
inject a temporary lock directory and verify exclusion from a separate test
process.

A future OAuth connection must use a distinct service/account namespace and
this protected-only contract. It must stay unavailable when protected storage
is unavailable. This change does not itself add OAuth or subscription access.

## Existing encryption keys

Voiceprint and account-bound transcript keys retain their established native
entry names. Legacy files are removed only after the exact replacement payload
has been independently read back. A failed write or readback leaves existing
files in place. Partial, corrupt, or conflicting records stop the operation
instead of authorizing a newly generated key. Restore does not overwrite a
damaged fallback record. Keep the original material for explicit recovery.
An interrupted cleanup may leave just the old key or ID file. A protected key
can still reopen when that remaining part exactly matches it; the leftover is
preserved. An unmatched partial record remains an error.

An existing valid legacy file can still be read when protected storage is
unavailable. Locked or denied stores fail explicitly. A missing file plus an
unavailable store does not authorize minting or installing a new production
key. New production key writes require verified protected storage. Directory-
injected file-write helpers are compiled only for synthetic tests;
they are not the protected-only OAuth API.

Explicit voiceprint rotation verifies protected-entry deletion first and
reports filesystem deletion errors. If a later file removal fails, the
operation reports failure; it does not claim an atomic cross-store deletion.
On unsupported platforms, rotation returns unavailable before deleting legacy
files. Existing encryption keys already lost by an earlier volatile backend
cannot be reconstructed by this change; existing recovery escrow is required.
Transcript setup uses the strict read result before creating recovery escrow,
so an unreadable key cannot be mistaken for a fresh account.

## Existing managed sign-in policy

Managed Supabase sign-in retains its existing restricted-file backup policy:
it may write a plaintext refresh-token file even after protected storage
succeeds, and use that file when the native store is unavailable. Unix
files are created with owner-only permissions before any token bytes are
written, then atomically replace the destination. Publication failures are
reported and staging files are removed. Windows uses inherited profile ACLs.
This is not keychain-only storage and must not be reused for a new OAuth
connection. Sign-out reports protected-entry or file deletion failure instead
of claiming the credential was removed. If protected and fallback tokens
conflict, automatic restore stops and requests explicit sign-in instead of
choosing a potentially stale token.

## Testing and platform limits

The native OS adapter is excluded from unit-test compilation. Production key
wrappers are inert in tests; test scenarios inject synthetic stores and fresh
temporary directories. Changing a filesystem root is never sufficient to
isolate an OS credential namespace. Tests cover volatile writes, failed and
wrong readback, locked/unavailable stores, conflicting and incomplete key
records, restart-style reopening and deletion failures without opening an OS
credential store.

Real platform validation requires separately authorized disposable entries,
never an existing account or encryption key. Until that lane runs, native
runtime behavior remains unverified on the corresponding platform.
