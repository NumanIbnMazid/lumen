# 04 — Cloud authentication: Supabase, Google, and Apple (operator guide)

## Purpose

This document is a **step-by-step checklist** for operators who need **Supabase Auth** working in the Lumen desktop app with **Google** and **email and password**. The **Sign in with Apple** button is not shown in the Lumen UI yet; the sections below still document how to configure Apple in Supabase when you want the project ready for a future app update.

**Related:** Turso URLs, tokens, and libSQL bearer behavior are covered in `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`.

---

## Concepts (read once)

There are **two different redirect URLs** in play. Mixing them up is the most common failure mode.

| Where | URL purpose |
|-------|-------------|
| **Google Cloud Console** (and **Apple** Services ID “Return URLs”) | Must include **Supabase’s** OAuth callback, typically `https://<project-ref>.supabase.co/auth/v1/callback`. The browser talks to Supabase; Google/Apple redirect **to Supabase**, not to Lumen. |
| **Supabase Dashboard → Authentication → URL Configuration → Redirect URLs** | Must include **Lumen’s** desktop callback: `http://127.0.0.1:57483/oauth/callback`. After Supabase completes the provider flow, it sends the user’s browser **to this URL**, where the Lumen app receives the authorization **code** and exchanges it (PKCE). |

Official Supabase references:

- [Login with Google](https://supabase.com/docs/guides/auth/social-login/auth-google)
- [Login with Apple](https://supabase.com/docs/guides/auth/social-login/auth-apple)
- [Redirect URLs](https://supabase.com/docs/guides/auth/redirect-urls) (behavior of Site URL vs redirect allow list)

---

## 1. Supabase — project and API keys

1. Open [Supabase Dashboard](https://supabase.com/dashboard) and select the project (or create one).
2. **Project Settings** (gear) → **API**.
3. Copy **Project URL** → use as `LUMEN_SUPABASE_URL` (example: `https://abcdefgh.supabase.co`).
4. Copy the **anon** / **publishable** public key → use as `LUMEN_SUPABASE_ANON_KEY`.
5. **Never** put the **service_role** key in the desktop app or in a committed `.env`.

Set these in the environment used to launch Lumen, then **restart** the app (Rust reads env at process start).

---

## 2. Supabase — allow the Lumen desktop redirect (required for Google / Apple)

1. Dashboard → **Authentication** → **URL Configuration** (labels vary slightly by UI version).
2. Under **Redirect URLs** (or “Additional redirect URLs”), **Add URL**.
3. Paste **exactly** (including `http`, `127.0.0.1`, port `57483`, and path):

   ```text
   http://127.0.0.1:57483/oauth/callback
   ```

4. Save.

**Checks:** no `https` here, not `localhost` (must be `127.0.0.1`), no trailing slash unless Supabase trims it for you—prefer the exact string above.

---

## 3. Google — Google Cloud Console

1. Open [Google Cloud Console](https://console.cloud.google.com/) and select or create a project.
2. If prompted, configure the **OAuth consent screen** (User type, app name, support email, scopes for sign-in—Supabase’s doc lists typical minimal scopes).
3. **APIs & Services** → **Credentials** → **Create Credentials** → **OAuth client ID**.
4. Application type: **Web application**.
5. Note the **Client ID** and **Client Secret** (you will paste them into Supabase in the next section).
6. Under **Authorized redirect URIs**, add the URI Supabase shows for Google—almost always:

   ```text
   https://<YOUR_PROJECT_REF>.supabase.co/auth/v1/callback
   ```

   Replace `<YOUR_PROJECT_REF>` with your real project reference (same host as `LUMEN_SUPABASE_URL`).

7. Save the OAuth client.

**Do not** put `http://127.0.0.1:57483/oauth/callback` in Google’s redirect list; that belongs only in Supabase (section 2).

---

## 4. Google — enable provider in Supabase

1. Dashboard → **Authentication** → **Providers** → **Google**.
2. Turn the provider **on**.
3. Paste **Client ID** and **Client Secret** from section 3.
4. Save.

Confirm section **2** (Lumen loopback URL) is still present in **Redirect URLs**.

---

## 5. Apple — Apple Developer (high level)

Apple’s UI changes over time; follow Supabase’s [Login with Apple](https://supabase.com/docs/guides/auth/social-login/auth-apple) for screenshots and field names. At a high level you need:

1. An **Apple Developer Program** membership.
2. An **App ID** with **Sign In with Apple** capability (for a real macOS/iOS app if you ship one; for web-based flows Supabase still documents Services ID setup).
3. A **Services ID** (identifiers like `com.example.lumen.auth`)—this is the “client id” style string Supabase often labels **Services ID** or **Client ID**.
4. A **Sign in with Apple** **Key** (`.p8` file), **Key ID**, and your **Team ID** (Apple Membership page).
5. Configure the **Services ID** web authentication: **Return URLs** must include Supabase’s callback, same shape as Google:

   ```text
   https://<YOUR_PROJECT_REF>.supabase.co/auth/v1/callback
   ```

6. **Primary App ID** / linking domains: follow Supabase’s Apple guide so the Services ID is allowed to delegate to your Supabase project.

Again: **not** the `127.0.0.1:57483` URL on Apple’s Return URLs—that is only in Supabase section 2.

---

## 6. Apple — enable provider in Supabase

1. Dashboard → **Authentication** → **Providers** → **Apple**.
2. Turn the provider **on**.
3. Fill **Services ID** (client identifier), **Secret Key** (contents of the `.p8` key), **Key ID**, and **Team ID** as shown in the Supabase form.
4. Save.

Confirm section **2** (Lumen loopback URL) is still present in **Redirect URLs**.

---

## 7. Email and password (optional)

1. **Authentication** → **Providers** → **Email**.
2. Enable **Email** sign-in (and **Confirm email** / **Secure email change** according to your policy).
3. If you do not allow public sign-up: **Authentication** → **Users** → **Add user** and create test accounts.

---

## 8. Verify in Lumen

1. Ensure `LUMEN_SUPABASE_URL` and `LUMEN_SUPABASE_ANON_KEY` are set; restart the app.
2. Open **Account** (sidebar).
3. Try **Continue with Google** and/or **email** sign-in. (The desktop UI does not show **Sign in with Apple** yet; the backend may still accept `apple` for future use.)

For OAuth: complete the browser flow; when the tab shows that you can return to Lumen, focus the app again. Failures usually mean section **2** or provider redirect misconfiguration.

---

## 9. Troubleshooting

| Symptom | Likely fix |
|---------|------------|
| `redirect_uri_mismatch` from **Google** | Google Cloud **Authorized redirect URIs** must include `https://<ref>.supabase.co/auth/v1/callback`, not the Lumen loopback. |
| Error after Google, mentioning **Supabase** redirect | Add `http://127.0.0.1:57483/oauth/callback` under Supabase **Redirect URLs** (section 2). |
| Apple “invalid client” / Services ID | Recheck Services ID string, Team ID, Key ID, and `.p8` pasted into Supabase; match Supabase’s Apple guide. |
| “Could not listen on port 57483” | Port in use; close duplicate Lumen instances or other software bound to that port. |
| Signed in but **Turso** errors | Auth succeeded; cloud DB bearer is separate. See `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md` (platform token vs JWT). |

---

## 10. Security reminders

- Rotate client secrets if they leak; never commit `.env` or Apple `.p8` to git.
- The **anon** key is public-by-design but still scope builds and Row Level Security to your product policy.
- Use **service_role** only on trusted servers, never in the desktop client.
