# Sending Versions to the Microsoft Store

`.github/workflows/store.yml` sends a released version to the Store: the package, What's
New (that version's part of `CHANGELOG.md`) and the certification notes (from
`listing.md`). The rest of the listing stays as it is in Partner Center, so changed
descriptions or pictures are still put in by hand. Microsoft checks every version before
anyone gets it.

## Set It Up (Once)

Only the owner of the Store account can do this.

1. In [Partner Center](https://partner.microsoft.com/dashboard), open Account Settings,
   then Tenants. Link a Microsoft Entra ID directory, or make a new one there.
2. Sign in to [Entra](https://entra.microsoft.com) as an administrator of that directory.
   Under App registrations, register an app called "Trundle Store Publishing"; nothing else
   on that form is needed. Note its **Application (client) ID** and **Directory (tenant)
   ID**.
3. In the app's Certificates & Secrets, add a client secret. Copy its **value** straight
   away, as it is shown only once. It lasts two years at most: note the date.
4. In Partner Center, under Account Settings, User Management, Microsoft Entra
   Applications, add that app with the **Manager** role.
5. Find the **Seller ID** in Partner Center, under Account Settings, Identifiers.
6. Give all four to GitHub. Each command asks for the value, so that it stays out of the
   command history:

   ```sh
   gh secret set STORE_TENANT_ID
   gh secret set STORE_CLIENT_ID
   gh secret set STORE_CLIENT_SECRET
   gh secret set STORE_SELLER_ID
   ```

## Try It

Run these in order. Each must work before the next:

```sh
gh workflow run store.yml -f tag=v1.1.0 -f mode=check    # signs in and looks; changes nothing
gh workflow run store.yml -f tag=v1.1.0 -f mode=draft    # sends it, but does not submit it
gh workflow run store.yml -f tag=v1.1.0 -f mode=submit -f replace_draft=true
```

Then have every release sent by itself:

```sh
gh variable set STORE_PUBLISH --body true    # "false" turns it off again
```

## Good to Know

- It stops if a submission is already open, as going on would delete a draft.
  `replace_draft=true` goes on. One that Microsoft is checking has to finish first.
- Do not edit in Partner Center a draft made this way: Microsoft says it can then no longer
  be submitted. Send it again instead.
- If it fails, the release on GitHub is not affected. Run it by hand once it is fixed, or
  upload the `Windows-Store-MSIX` file in Partner Center.
- Microsoft's submission service does not work for apps on its newer pricing ("Pricing
  Version 2"). `check` does not show that, but `draft` does.
