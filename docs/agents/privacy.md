# Privacy

The repo is public, and so is every push, even to a draft pull request. A push
cannot be taken back. Pass this checklist before each one.

## What never gets out

- the name of a Tracker, or anything that points to one,
- a domain, an IP address or a Discord id of the Admin,
- the name of a Friend,
- a personal path, such as a home folder,
- the hardware or a provider of the Admin,
- a secret, even an expired one.

Two facts may be told: the handle Amaroke, and being French. A provider is named
as what the repo sets up, never as what the Admin uses. An example uses
`example.com` and the addresses the docs already use.

The Origin of an issue names its Friend on purpose, as
[the issue tracker](issue-tracker.md) sets out. That is the only exception, and
it stays in the issue.

## Before every push

1. Commit, then read the whole diff and the commit messages:

   ```bash
   git fetch origin
   git log -p --format=%B origin/main..HEAD
   ```

2. Search them for the words of the Admin. The Admin keeps them outside the
   repo, in `~/.jellynas-private-words`, one per line. If the file is missing or
   empty, stop and ask the Admin to fill it in.

   ```bash
   words=~/.jellynas-private-words
   test -s "$words" || echo "STOP: no list of words"
   git log -p --format=%B origin/main..HEAD |
     grep -n -i -F -f <(tr -d '\r' < "$words" | grep .)
   ```

   Printing nothing at all means no word was found.

3. Search them for secrets:

   ```bash
   gitleaks git --redact --log-opts="origin/main..HEAD"
   ```

4. Open every new image in full size and read everything it shows. Then look at
   its metadata, and remove it:

   ```bash
   exiftool -a -G1 <image>
   exiftool -all= -overwrite_original <image>
   ```

5. Read the title and the text of the pull request the same way.

## When something turns up

Do not push. Rewrite the commits that hold it, since a later commit that removes
it leaves it in the history. Report it to the Admin in the session, never in an
issue, a pull request or a commit message.
