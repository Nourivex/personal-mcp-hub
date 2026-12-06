# Plan: Direct Google OAuth (`auth.nour.web.id` / `mcp.nour.web.id`)

## Goal
Replace the default Supabase OAuth redirect (`https://yhrnwwjzgtlenukygjop.supabase.co/auth/v1/callback`) with a direct Google OAuth flow handled by `personal-mcp-hub` so that Google's consent screen displays our own domain (`auth.nour.web.id` or `mcp.nour.web.id`) instead of `*.supabase.co`, without requiring a paid Supabase Pro Custom Domain.

## Proposed Architecture
1. **Environment Variables (`src/env.ts` & `.env.example`):**
   - `GOOGLE_OAUTH_CLIENT_ID`
   - `GOOGLE_OAUTH_CLIENT_SECRET`
   - `GOOGLE_OAUTH_REDIRECT_URI` (e.g., `https://mcp.nour.web.id/dashboard/auth/google/callback` or `https://auth.nour.web.id/dashboard/auth/google/callback`)

2. **Server Routes (`src/dashboard.ts`):**
   - `GET /dashboard/auth/google`:
     - Generates a cryptographic `state` + PKCE `code_verifier` / `nonce` stored in an `HttpOnly; SameSite=Lax` cookie.
     - Redirects the user directly to `https://accounts.google.com/o/oauth2/v2/auth` with `scope=openid email profile`, `redirect_uri`, `state`, and `nonce`.
   - `GET /dashboard/auth/google/callback`:
     - Verifies `state` against the signed/HttpOnly cookie.
     - Exchanges `code` at `https://oauth2.googleapis.com/token` using `GOOGLE_OAUTH_CLIENT_ID` + `GOOGLE_OAUTH_CLIENT_SECRET`.
     - Extracts `id_token` from Google's response.
     - Calls `supabase.auth.signInWithIdToken({ provider: 'google', token: id_token, nonce })` to create/fetch the user in Supabase `auth.users` and obtain a standard Supabase session (`access_token`, `refresh_token`).
     - Sets the dashboard session cookie and redirects to `/dashboard`.

3. **Google Cloud Console & DNS Configuration:**
   - Add `https://mcp.nour.web.id/dashboard/auth/google/callback` (and/or `https://auth.nour.web.id/...` if mapped to the same Render service) to **Authorized redirect URIs**.
   - Keep `https://yhrnwwjzgtlenukygjop.supabase.co/auth/v1/callback` during migration if needed, then remove once verified.
   - Complete Google OAuth **Branding Verification** (Privacy Policy & Terms URLs) to show the custom App Name cleanly.

4. **Fallback / Compatibility:**
   - If `GOOGLE_OAUTH_CLIENT_ID` / `GOOGLE_OAUTH_CLIENT_SECRET` are not configured, fall back to the existing Supabase `buildSupabaseGoogleLoginUrl(env)` flow.
