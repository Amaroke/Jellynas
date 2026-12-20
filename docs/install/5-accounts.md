# 5. Create the Accounts

Requires [Deploy](4-deploy.md).

## What it does

Each person has one Account, with one password for every app. You create it. No
one can sign up.

Two services do it: [lldap](https://github.com/lldap/lldap) keeps the Accounts,
and [Authelia](https://www.authelia.com) signs people in to the apps that cannot
read lldap themselves.

## How it works

| App            | How it checks the password                         |
| -------------- | -------------------------------------------------- |
| Jellyfin       | It asks lldap, with its LDAP plugin                |
| Seerr          | It asks Jellyfin                                   |
| Aurral, Kavita | They send the person to Authelia, which asks lldap |

Jellyfin reads lldap itself because its apps for TV and phone cannot open the
page of Authelia.

Three groups decide what an Account may do:

| Group               | Effect                                            |
| ------------------- | ------------------------------------------------- |
| `jellynas_users`    | May sign in. Every Friend and the Admin is in it  |
| `jellynas_admins`   | The Admin. Authelia asks them for a second factor |
| `jellynas_disabled` | May not sign in. `policy` creates this group      |

A Friend changes their password in Jellyfin, and the new one works everywhere.
Nothing sends email, so a forgotten password goes through you.

### The idle Accounts

`policy` looks at the last activity of each Account every night, in Jellyfin,
Kavita, Seerr, Aurral and Authelia. The Admin, and an Account named `test`, are
left alone.

| After                  | What happens                                                    |
| ---------------------- | --------------------------------------------------------------- |
| 1 month                | The Account is disabled, and the Friend is told on Discord      |
| 3 months, less 14 days | The Friend is told the day of the deletion                      |
| 3 months               | You are asked to delete the Account. `policy` never deletes one |

An Account nobody ever used counts from its creation, and you are asked to delete
it after the first month.

A Disabled Account gets a random password and leaves `jellynas_users`. Its
sessions end. If the [Credit](../modules/ratio.md#the-credit) is on, what it has
left goes to you, and comes back if you enable the Account again.

This only runs when `policy` can read all five apps. If one is missing, nobody is
ever disabled.

## Before you start

- **Never change `LLDAP_KEY_SEED` or `AUTHELIA_STORAGE_ENCRYPTION_KEY` later.**
  The first makes every password useless, the second makes the database of
  Authelia unreadable.
- `policy` gets full rights on lldap, because it has to disable an Account.
  Jellyfin gets the right to change passwords. A flaw in one of them reaches the
  Accounts.

## Set it up

### 1. Fill in the secrets

In `.env`, put a different random value in each variable of the Accounts block:

```bash
openssl rand -hex 32
```

| Variable                                                                                  | What it is for                                                                |
| ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `LLDAP_ADMIN_PASSWORD`                                                                    | Your login to lldap, with the user `admin`. Read at the first start only      |
| `LLDAP_JWT_SECRET`, `LLDAP_KEY_SEED`                                                      | lldap itself                                                                  |
| `LLDAP_AUTHELIA_PASSWORD`, `LLDAP_POLICY_PASSWORD`, `LLDAP_RATIO_PASSWORD`                | The services that read lldap. Leave the last one empty to keep the Credit off |
| `AUTHELIA_SESSION_SECRET`, `AUTHELIA_STORAGE_ENCRYPTION_KEY`, `AUTHELIA_OIDC_HMAC_SECRET` | Authelia itself                                                               |
| `AURRAL_OIDC_CLIENT_SECRET`, `KAVITA_OIDC_CLIENT_SECRET`                                  | The sign-in of Aurral and Kavita                                              |

Then apply them:

```bash
docker restart doco-cd
```

### 2. Create the keys of Authelia

Authelia restarts in a loop until it finds its signing key and the digest of the
two last secrets. Create them from the Clone, in `bash`:

```bash
. <(grep -E '^(APPDATA_ROOT|[A-Z]+_OIDC_CLIENT_SECRET|PUID|PGID)=' .env)
image="$(docker inspect -f '{{.Config.Image}}' authelia)"
docker run --rm -u "$PUID:$PGID" -v "$APPDATA_ROOT/authelia:/keys" "$image" \
  authelia crypto pair rsa generate --directory /keys
for client in aurral kavita; do
  upper="$(echo "$client" | tr '[:lower:]' '[:upper:]')"
  variable="${upper}_OIDC_CLIENT_SECRET"
  docker run --rm "$image" \
    authelia crypto hash generate pbkdf2 --variant sha512 \
    --password "${!variable}" |
    sed -n 's/^Digest: //p' > "$APPDATA_ROOT/authelia/$client.digest"
  chown "$PUID:$PGID" "$APPDATA_ROOT/authelia/$client.digest"
done
docker restart authelia
```

### 3. Create the groups and the services

Open `https://lldap.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and sign in as `admin`.

1. In Groups, create `jellynas_users` and `jellynas_admins`.
2. In Users, create one user per service:

   | User       | Password                     | Group to add it to       |
   | ---------- | ---------------------------- | ------------------------ |
   | `authelia` | `LLDAP_AUTHELIA_PASSWORD`    | `lldap_strict_readonly`  |
   | `policy`   | `LLDAP_POLICY_PASSWORD`      | `lldap_admin`            |
   | `ratio`    | `LLDAP_RATIO_PASSWORD`       | `lldap_strict_readonly`  |
   | `jellyfin` | A new one, for the next page | `lldap_password_manager` |

   lldap asks for an email. Any address under `jellynas.invalid` will do: that
   ending never receives mail.

### 4. Create the people

1. Create your own user, and add it to `jellynas_users` and `jellynas_admins`.
2. Create one user per Friend, and add it to `jellynas_users`.

The username is the one they type to sign in. The display name is the one the apps
show. Give each Friend a long random password over a private channel, and ask them
to change it in Jellyfin.

A user named `test` in `jellynas_users` is handy to see what a Friend sees.
`policy` disables it every night in Jellyfin, so enable it when you need it.

## Check that it works

1. Authelia answers at `https://auth.<DOMAIN>:<CADDY_HTTPS_PORT>`, and your own
   Account signs in.
2. Authelia asks you to register a second factor. It wants to mail you a code, and
   since nothing sends mail, it writes it in a file:

   ```bash
   cat "$APPDATA_ROOT/authelia/notification.txt"
   ```

3. After the [next page](6-jellyfin.md), the same password opens Jellyfin.

## Day to day

**A Friend forgot their password.** Set a new one in lldap.

**A Friend leaves.** Put their username in `${APPDATA_ROOT}/policy/idle.json` as
`"<username>": {"flagged": true}`, then restart `policy`. It disables the Account
and tells the Friend. You then delete it from lldap and from each app.

**A Disabled Account comes back.** In lldap, add it to `jellynas_users`, take it
out of `jellynas_disabled` and give it a new password. `policy` does the rest at
its next pass. Restart it to have it at once.

```bash
docker restart policy
docker logs policy 2>&1 | grep "Idle Accounts"
```

## Troubleshooting

**Authelia restarts in a loop.** Its logs name the missing file or variable. If
they say the database cannot be opened, look at
`${APPDATA_ROOT}/authelia/db.sqlite3`: when it is a folder, stop `policy` and
`authelia`, replace it with an empty file that belongs to `PUID`, and start both.

**The right password is refused by Authelia.** After 5 wrong ones in 10 minutes,
it refuses the Account for an hour. Lift it with:

```bash
docker exec authelia authelia storage bans user revoke <username>
```

**Someone signs in to lldap but nowhere else.** They are not in `jellynas_users`.

**I changed the secret of Aurral or Kavita.** Run step 2 again without its `crypto
pair` command. For Kavita, also write the new secret in its
[settings](../modules/books.md).

Next: [Jellyfin](6-jellyfin.md).
